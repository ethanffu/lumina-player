# macOS platform plan

Status: Phase 4 macOS P0/P3 foundation draft (2026-12-18, base `main` `3b7ce1d`;
`main` later advanced to `47a03aa` with PR #14 merging the cross-platform
compile-check workflow while this PR was open).
This document describes the architecture, packaging and verification plan for a
native macOS build. No macOS backend or release artifact exists yet;
everything involving macOS compilation, runtime behavior, signing or
notarization is **unverified** until exercised on a Mac or macOS CI runner.

Related paths:

- `packaging/macos/Info.plist` — bundle metadata template.
- `packaging/macos/entitlements.plist` — hardened-runtime entitlements template.
- `packaging/macos/build-app.sh` — unsigned `.app` layout assembler (Linux-runnable).
- `packaging/macos/build-dmg.sh` — macOS `hdiutil` DMG draft.
- `packaging/macos/sign-and-notarize.sh` — Developer ID signing/notarization draft.
- `packaging/macos/homebrew/lumina-player.rb.template` — Homebrew cask draft.
- `packaging/macos/README.md` — packaging layout, usage and validation notes.
- `assets/macos/README.md` — icon and menu bar asset requirements.
- `docs/OWNERSHIP.md` — Tiller-owned macOS paths and Compass-owned shared paths.
- `docs/ARCHITECTURE.md` — cross-platform roadmap and frame/ownership invariants.

## Current state (2026-12-18, main 3b7ce1d)

- There is no macOS platform backend yet. `crates/lumina-platform/src/lib.rs`
  compiles `inhibit`, `mpris`, `niri`, `window`, `notify_desktop`, `tray` and
  `watcher` only under `cfg(all(target_os = "linux", not(target_env = "ohos")))`.
  Off Linux desktop, `PlatformBridge` is a reduced stub: `start_with_channel`
  creates only the crossbeam command channel, `update` ignores playback state,
  `watch_library_folders` / `notify_track_change` are no-ops,
  `tray_watcher_active` returns `false`, and `shutdown` is empty.
  `AlwaysOnTopOutcome` / `set_always_on_top` fall back to
  `AlwaysOnTopOutcome::Unsupported(...)`.
- `crates/lumina-platform/src/ipc.rs` compiles on all targets: the shared
  `IpcRequest` protocol and Unix-domain-socket transport are behind
  `cfg(unix)` (so they are available on macOS), and non-Unix targets use
  protocol types plus no-op stubs. The default socket is
  `$LUMINA_SOCKET`, else `$XDG_RUNTIME_DIR/lumina-player.sock`, else an
  owner-only per-UID directory under the temporary directory.
- `crates/lumina-platform/src/power.rs` returns non-fatal
  `PlatformError::Other("... is not supported on this platform")` errors for
  suspend and lock screen off Linux desktop.
- `crates/lumina-platform/src/dialog.rs` uses `rfd`, which selects native
  panels on macOS. `DialogLabels` and the file filters built from
  `MEDIA_EXTENSIONS`, `PLAYLIST_EXTENSIONS` and `SUBTITLE_EXTENSIONS` are
  platform-neutral.
- `crates/lumina-backend-mpv/src/lib.rs` gates `renderer_egl` to Linux desktop
  (`cfg(all(target_os = "linux", not(target_env = "ohos")))`). On every other
  target, including macOS, `engine/mod.rs` `create_renderer` selects
  `SwRenderer` (`MPV_RENDER_API_TYPE_SW`) directly, and `RendererKind::Software`
  is reported. The Linux desktop path keeps EGL/OpenGL FBO + PBO readback with
  `LUMINA_RENDERER=sw` forcing the software fallback.
- `HwDecMode` in `crates/lumina-core/src/backend.rs` exposes `AutoSafe`,
  `VaApi`, `NvDec`, `Vulkan` and `Off`. `AutoSafe` maps to libmpv
  `hwdec=auto-safe`; there is no explicit `VideoToolbox` variant or backend
  capability query yet.
- `crates/lumina-app/src/main.rs` uses `gpui_platform::application()` and
  opens the main window with `WindowDecorations::Client`. It wires
  `PlatformBridge::start_with_channel` and the shared IPC server for every
  target; on macOS those currently compile to the stubs above. There is no
  macOS application delegate, menu bar, Apple Event open-file handler or
  `NSApplication` activation-policy setup.
- `crates/lumina-core/src/playlist.rs` defines the extension lists used by
  scanning and dialogs: `VIDEO_EXTENSIONS` (`mp4`, `mkv`, `webm`, `mov`, `avi`,
  `flv`, `ts`, `m4v`), `AUDIO_EXTENSIONS` (`mp3`, `flac`, `wav`, `ogg`, `opus`,
  `m4a`, `aac`, `cue`), `MEDIA_EXTENSIONS` (union of the video and audio
  lists), `PLAYLIST_EXTENSIONS` (`m3u`, `m3u8`) and `SUBTITLE_EXTENSIONS`
  (`srt`, `ass`, `ssa`, `vtt`, `sub`).
- `crates/lumina-app/Cargo.toml` target-gates `gpui_platform` Linux features
  (`wayland`, `x11`) to Linux desktop and uses plain `gpui_platform` elsewhere;
  shared compile gates from PRs #11–#13 compile on Linux but macOS has not been
  compiled in this workspace yet.
- `.github/workflows/ci.yml` runs only on `ubuntu-24.04`. It does not run
  macOS tests. `.github/workflows/cross-platform.yml` (from PR #14, merged as
  `47a03aa` after this branch's base `3b7ce1d`) adds Windows and macOS
  (`macos-15`) compile-check jobs running
  `cargo check --workspace --all-targets --locked`. On PR #17 the
  `macOS compile check` job passed; it is a compile check only — no macOS
  unit, headless software-renderer, bundle or signing tests run there yet.
- `packaging/macos/**`, `assets/macos/**` and this document are the new
  Tiller-owned foundation files. They do not add Rust code, dependencies,
  workflows or secrets.

## Platform integration plan

The long-term shape is Tiller-owned modules under
`crates/lumina-platform/src/macos/**`, dispatched from the existing shared
`PlatformBridge` façade in `crates/lumina-platform/src/lib.rs`. Compass owns
the shared wiring (`mod` declarations, `PlatformBridge` fields/arms,
`PlatformError` additions, target dependencies). Native macOS APIs require
Objective-C/AppKit/IOKit/MediaPlayer/UserNotifications bindings; adding crates
such as `objc2` and framework bindings is a new-dependency decision that
requires Helm/owner approval and a manifest change by Compass. Until that is
approved, the plan below documents API choices rather than implementing them.

### Now Playing and media keys

- **Now Playing**: on playback state/track changes pushed through
  `PlatformBridge::update(snapshot, playlist, artist, album, art_url, tray)`,
  populate `MPNowPlayingInfoCenter.default().nowPlayingInfo` (or the macOS
  equivalent property) with title, artist, album, duration, elapsed time,
  playback rate, and artwork decoded from the cached local art URL. Publish
  only when the significant state changes (track, status, position after
  seek, rate) plus periodic refreshes, mirroring the Linux MPRIS push logic in
  `lumina-platform/src/lib.rs`; clear or reset on stop/idle.
- **Remote commands**: register handlers on `MPRemoteCommandCenter`:
  `playCommand`, `pauseCommand`, `togglePlayPauseCommand`, `nextTrackCommand`,
  `previousTrackCommand`, `changePlaybackPositionCommand` (and optionally
  skip forward/back). Each handler sends the matching `PlatformCommand`
  (`Play`, `Pause`, `TogglePlayPause`, `Next`, `Previous`,
  `SetPositionForTrackMicros` / `SetPositionMicros`) through the existing
  `Sender<PlatformCommand>` and returns an appropriate command status. Map
  `PlaybackStatus` back to `MPNowPlayingPlaybackState`/rate. Track-scoped seeks
  can reuse `snapshot_track_identity` and `track_position_relative_secs`.
- All mappings from `PlayerSnapshot`/`TrayLabels` to platform values should be
  kept as pure Rust helper structs/functions in `src/macos/**` where possible
  so they can be unit-tested on Linux without AppKit.

### Idle inhibition

- Implement an inhibitor analogous to the Linux `inhibit` module using IOKit
  power assertions: create an assertion while
  `snapshot.status == PlaybackStatus::Playing && snapshot.source.is_some()`
  (for example `kIOPMAssertionTypeNoDisplaySleep` / `PreventUserIdleDisplaySleep`
  or `kIOPMAssertionTypeNoIdleSleep`, name chosen after testing on real Mac),
  release it on pause, stop, EOF, idle or `shutdown`, and keep the cookie/lifecycle
  logic idempotent like `PlatformBridge.inhibit_active`. Assertion failures
  should log at debug level and disable the feature rather than abort playback.

### Menu bar (`NSStatusItem`)

- Create an `NSStatusBar.system.statusItem` with an `NSMenu` on the main thread
  once AppKit is initialized. Initial items: **Show/Hide** (toggles window
  visibility via `PlatformCommand::ToggleWindow`), **Play/Pause**
  (`TogglePlayPause`), **Next** (`Next`), **Previous** (`Previous`), **Quit**
  (`Quit`), using the active `TrayLabels`/localized strings pushed in
  `TrayUpdate` (reuse `i18n` labels from `lumina-ui`; do not hardcode new
  user-facing strings outside the catalog).
- Use a monochrome template status image with `setTemplate(true)` so macOS
  adapts it to dark/light menu bars; see `assets/macos/README.md` for exact
  size and alpha requirements. Until reviewed artwork exists, a system symbol
  (SF Symbol / `NSImageNameStatusAvailable`) is an acceptable fallback.
- Menu updates must be marshalled to the main thread; the playback update path
  arrives from the UI loop, not necessarily the AppKit main thread.
- Menu bar availability requires deciding whether the app hides the Dock icon
  (`NSApplicationActivationPolicyAccessory`) like a pure menu bar player or
  remains a regular app. For the pilot, keep the regular app policy and add a
  status item; changing activation policy affects window/menu behavior and
  needs owner UX approval.

### Always-on-top

- macOS sets window stacking with `NSWindow.level` (for example
  `NSFloatingWindowLevel` when pinned, `NSNormalWindowLevel` when unpinned)
  and may need `collectionBehavior` adjustments for fullscreen/Spaces.
  Implement this behind the shared `AlwaysOnTopOutcome` contract:
  return `Applied(true/false)` after applying the level, and
  `Unsupported(reason)` when no `NSWindow`/handle is available or the window
  cannot be mutated. Compass replaces the `cfg(not(all(target_os = "linux",
  ...)))` stub arm in `crates/lumina-platform/src/lib.rs` with a macOS arm
  delegating to `src/macos/window.rs`.
- The UI already interprets `AlwaysOnTopOutcome::Applied` /
  `WaylandCompositorManaged` / `Unsupported`; keep the shared enum unchanged
  and validate with the existing UI behavior and tests on macOS.

### Single instance and file open

- Finder/LaunchServices opens documents by sending Apple Events
  (`application:openFiles:`, newer `application:openURLs:`) to the app. For
  that to happen, `Info.plist` must declare `CFBundleDocumentTypes`
  (`packaging/macos/Info.plist` lists explicit extensions matching the
  `lumina-core` extension constants). A macOS app delegate must handle those
  events and inject `PlatformCommand::OpenPaths { paths, enqueue: false }`
  plus `Raise` into the shared command channel, using
  `lumina_platform::source_from_arg` conventions for path/URI conversion.
- Two routing designs remain open and can be combined:
  1. **Apple Event to primary**: the app delegate in the primary receives open
     events from LaunchServices; a second launch of the app bundle is routed by
     LaunchServices to the existing instance if the bundle is not marked
     multi-instance. This is the native macOS behavior and should be the primary
     path for Finder/Open With.
  2. **Existing Unix socket IPC**: `lumina-platform/src/ipc.rs` already compiles
     on macOS (`cfg(unix)`), so CLI invocations from a terminal can forward
     paths over the socket (`LUMINA_SOCKET` override works; without
     `XDG_RUNTIME_DIR` the socket is placed in an owner-only per-UID temp
     directory). This reuses `PlatformCommand::OpenPaths` handling in
     `lumina-app/src/main.rs` unchanged.
- Open question: whether `applicationShouldHandleReopen` / dock-click should
  also emit `Raise`/`ToggleWindow`, and whether `LSMultipleInstancesProhibited`
  should be set in `Info.plist` (not set in the draft). Avoid forwarding launch
  flags (`--hwdec`, `--software-render`) across instances; keep the existing
  rejection behavior in `lumina-app/src/main.rs`.

### Notifications

- `UNUserNotificationCenter` requires a proper app bundle and explicit user
  authorization; it may also behave differently for unsigned/ad-hoc builds
  and requires a bundle identifier/entitlement strategy and a notification
  delegate on the main thread. Track-change notifications are therefore
  **deferred** for the pilot: keep the existing no-op `notify_track_change`
  path on macOS until signing/bundle identity is settled and the owner
  approves the permission prompt UX. Once enabled, map
  `PlatformBridge::notify_track_change(title, artist, album,
  now_playing_fallback, art_url)` to a local notification with title/body and
  optional attachment from the cached artwork; never request permission at
  startup without a user-visible reason.

### Power actions

- `crates/lumina-platform/src/power.rs` currently exposes `suspend`,
  `lock_screen`, and blocking wrappers; non-Linux targets return clean
  non-fatal errors. The macOS backend should implement these behind target
  gates while preserving the same `Result<(), PlatformError>`/`PlatformError::Other`
  contracts and the sleep-timer behavior in the UI:
  - Suspend: IOKit power management (`IOPMSleepSystem` or a documented
    user-space equivalent) with an error result if the call is denied; do not
    shell out silently without checking exit status.
  - Lock screen: a supported login/session API (for example `SACLockScreenImmediate`
    from `login.framework` or an approved alternative); verify availability and
    entitlement/App Store implications on real hardware before choosing.
- Neither implementation is included in this foundation PR; both need unit
  coverage of their pure argument/result mapping plus manual Mac verification.

## Video bridge plan

### libmpv and hardware decoding

- libmpv is the playback backend on macOS as on Linux. The MVP/baseline is the
  existing cross-platform software renderer (`MPV_RENDER_API_TYPE_SW`), which
  is already selected automatically by `engine/mod.rs` on non-Linux targets.
  `HwDecMode::AutoSafe` passes libmpv `hwdec=auto-safe`; on macOS libmpv is
  expected to select VideoToolbox when available, but this must be verified
  against the libmpv build shipped/linked on macOS.
- Explicit hardware decode (`hwdec=videotoolbox` / `videotoolbox-copy`) is not
  representable in `HwDecMode` today. Adding `HwDecMode::VideoToolbox`
  (and likely a capability query on `PlaybackBackend`) is a shared
  `crates/lumina-core/src/backend.rs` change owned by Compass; Tiller will
  supply the proposed mapping and tests. For the software renderer the exact
  copy-back mode (`videotoolbox-copy` vs `videotoolbox`) must be confirmed on
  macOS, because GPU-surface frames cannot be read by `MPV_RENDER_API_TYPE_SW`
  without a copy-back path. Runtime checks are tracked in the
  [macOS verification checklist](#macos-verification-checklist).
- Build/link considerations: `libmpv2`/`libmpv2-sys` need libmpv headers and a
  linkable `libmpv.dylib` on the macOS build host (for example via Homebrew
  `mpv` for development, or a bundled dylib for distribution). This is
  unverified on the current Linux host and is part of the P0 compile-baseline
  slice.

### Planned zero-copy renderer

- `docs/ARCHITECTURE.md` roadmap lists macOS video presentation as
  `CVPixelBuffer` → `gpui::surface()` zero-copy, with `lumina-backend-mpv`
  reusing libmpv (`hwdec=videotoolbox`) and GPUI Metal for the UI.
- Planned Tiller-owned module: `crates/lumina-backend-mpv/src/renderer_macos.rs`
  (with Compass adding the `cfg(target_os = "macos")` module declaration in
  `src/lib.rs` and any target dependencies). It should eventually combine
  libmpv's render API on macOS with Metal/CVPixelBuffer/IOSurface-backed
  frames and present into GPUI's Metal surface without a CPU BGRA readback.
  Exact libmpv render API type, GPUI 0.3 surface API, color management/HDR
  handling and frame lifetime rules must be surveyed on macOS before
  implementation; keep the `drop_image` invariant for any replaced GPU image.
- Until that lands, the software `MPV_RENDER_API_TYPE_SW` path with BGRA
  `VideoFrame`/`FrameExchange` remains the supported baseline. The current
  shared contracts (`FrameExchange`, `VideoFrame`, `PixelFormat` in
  `crates/lumina-backend-mpv/src/frame.rs`, with only `Bgra8`) are sufficient
  for the baseline; a zero-copy path will need a Compass-approved contract
  extension (for example an IOSurface/Metal frame handle or a renderer-private
  bridge) rather than changing `lumina-ui` ad hoc.
- Linux-verifiable: compile checks for non-macOS code only (Linux does not
  compile `cfg(target_os = "macos")` branches), pure-Rust tests for any
  extracted mapping logic, docs and script validation. Not Linux-verifiable:
  linking against libmpv.dylib, Metal/CVPixelBuffer rendering, VideoToolbox
  decode, HDR/color, resize/occlusion behavior, GPU memory stability and
  performance. Those require the macOS CI runner for compile/headless-SW
  checks and owner hardware for interactive zero-copy GUI validation.

## Packaging plan

### `.app` layout

`packaging/macos/build-app.sh` assembles an unsigned bundle layout:

```text
Lumina Player.app/
└── Contents/
    ├── Info.plist                  # rendered from packaging/macos/Info.plist
    ├── MacOS/
    │   └── lumina-player           # built executable (755)
    ├── Resources/
    │   ├── LICENSE
    │   ├── NOTICE
    │   └── LuminaPlayer.icns       # copied if assets/macos/LuminaPlayer.icns exists
    └── Frameworks/                 # optional, if --frameworks-dir is supplied
        └── *.dylib                 # copied unchanged; rpath/signing not handled
```

The script requires `--bin`/`LUMINA_BIN` (or finds a default target output),
uses `python3` + `plistlib` to substitute tokens and validate the rendered
plist, refuses placeholder leftovers, and never signs or notarizes. It is
Linux-runnable so bundle assembly can be checked in CI; it warns on non-Darwin
that macOS validation/launch was not performed.

### `Info.plist` template and placeholders

`packaging/macos/Info.plist` is a valid XML property list with three tokens:

| Token | Key | Source / default |
| :--- | :--- | :--- |
| `@@VERSION@@` | `CFBundleShortVersionString` | `[workspace.package] version` in root `Cargo.toml` (currently `0.1.0`), or `--version` |
| `@@BUILD_NUMBER@@` | `CFBundleVersion` | `--build-number` / `LUMINA_BUILD_NUMBER` (default `1`); CI should pass a monotonic numeric value |
| `@@MIN_MACOS@@` | `LSMinimumSystemVersion` | `--min-macos` / `LUMINA_MIN_MACOS`; placeholder/choice proposal `13.0` pending owner confirmation |

Key decisions in the template:

- Bundle identifier `io.github.ethanffu.LuminaPlayer`, executable
  `lumina-player`, name/display name `Lumina Player`, package type `APPL`,
  icon file `LuminaPlayer`, principal class `NSApplication`,
  `NSHighResolutionCapable` true, category `public.app-category.video`,
  Apache-2.0 copyright string.
- Minimum OS `13.0` is a placeholder to confirm against GPUI/Metal and the
  libmpv/FFmpeg deployment target on real hardware; changing it is a one-line
  token/argument change.
- `CFBundleDocumentTypes` declares separate Video, Audio, Playlist and
  Subtitle groups with `CFBundleTypeRole = Viewer` and
  `LSHandlerRank = Alternate` (the player should not forcibly steal the
  system default handler from QuickTime/mpv). Extensions mirror
  `crates/lumina-core/src/playlist.rs` exactly; Video/Audio also declare
  `LSItemContentTypes` `public.movie`/`public.audio`. The subtitle group is
  included because core discovers external subtitles, though its runtime
  open-as-media behavior still needs testing; revisit roles/ranks after
  real LaunchServices testing.
- `NSAppleEventsUsageDescription` is intentionally **omitted**: receiving open
  document Apple Events from Finder/LaunchServices does not require it; it is
  only needed if the app sends Apple Events to other applications. Add it
  alongside any future scripting/automation feature.
- No `CFBundleURLTypes` are declared because no custom URL scheme exists yet.
- `LSEnvironment` is not used to inject a PATH; helper discovery is discussed
  below and belongs in shared core.

### Universal binary vs arm64-first

- Release goal: universal `arm64` + `x86_64` executable produced by building
  both Rust targets on macOS and combining with `lipo` (or an equivalent
  approved toolchain), then placing the universal binary at
  `Contents/MacOS/lumina-player`. Universal libmpv/FFmpeg dylibs must match
  both architectures if bundled.
- Pilot option: arm64-only first to reduce build/link complexity on Apple
  Silicon and the `macos-15` runner; Intel users would be unsupported until a
  universal build is enabled. This is an owner decision (see open questions);
  neither path has been built or verified here.

### Bundling libmpv and rpath

- Distribution candidates:
  1. **Bundle libmpv**: copy `libmpv.*.dylib` and required non-system codec
     dylibs into `Contents/Frameworks/`, rewrite install names/rpaths with
     `install_name_tool` (`@executable_path/../Frameworks`, each dylib's `-id`
     and dependent paths), sign all nested dylibs first, and ship LGPL/GPL
     notices plus corresponding-source information analogous to the Linux
     AppImage notes in `docs/PACKAGING.md`. This keeps the app self-contained
     for ordinary users and Gatekeeper/notarization review. Needs license
     review and an owner decision on which Homebrew/upstream libmpv build to
     redistribute.
  2. **Homebrew dependency**: link against Homebrew's `libmpv` and document
     `brew install mpv`; simpler locally but leaves absolute `/opt/homebrew`
     (arm64) or `/usr/local` (Intel) rpaths, breaks on machines without
     Homebrew or with different prefixes, and complicates signed/notarized
     distribution. Not recommended for release artifacts unless owner
     explicitly chooses it for the pilot.
- `build-app.sh --frameworks-dir DIR` only copies top-level `*.dylib` files
  unchanged to make layout/signing scripts testable; it does not rewrite
  install names or add rpaths. Decide the bundling strategy before adding
  those macOS-only steps.

### DMG and Homebrew cask

- `packaging/macos/build-dmg.sh` stages `Lumina Player.app` plus an
  `/Applications` symlink and calls `hdiutil create -format UDZO`; it errors
  clearly on non-Darwin, supports `--help`, and does not sign or notarize.
  Custom volume icon/background layout is deferred.
- `packaging/macos/homebrew/lumina-player.rb.template` is a cask draft with
  `@@VERSION@@`, `@@DMG_URL@@` and `@@SHA256@@` placeholders, `desc`,
  `homepage`, `app "Lumina Player.app"` and a `zap` stanza. Publishing requires
  the owner to choose/create a tap or tap repository and approve a release
  workflow; no tap, release secrets or workflow are added by this PR. Cask
  path entries in `zap` should be checked against the actual `directories`
  crate paths on macOS and adjusted when verified.

### Helper binaries (`ffmpeg`, `yt-dlp`) and PATH

- Finder-launched apps get a minimal launchd environment, not the user's
  shell `PATH`; `/opt/homebrew/bin` and `/usr/local/bin` are typically absent.
  `lumina-core` locates `ffmpeg` via `export::detect_ffmpeg_binary` and
  `yt-dlp`/`youtube-dl` via `stream` helpers by reading `PATH`
  (`find_in_path`), with explicit overrides `export.ffmpeg_path` and
  `network.ytdl_path` in `config.toml`. Clip export, contact sheets, video
  probing, embedded subtitle extraction and yt-dlp resolution therefore fail
  or skip on a Finder-launched app unless the binary is configured or found.
- Options to decide with Compass/Helm (shared `lumina-core` change):
  1. Extend the shared lookup to probe standard macOS locations
     (`/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`) plus an optional
     bundled `Contents/Helpers/` directory via an env override or executable
     relative path, while keeping explicit config paths highest priority.
  2. Bundle helper binaries in `Contents/Helpers/` (and `.app` archive size,
     update cadence, license/notice obligations for ffmpeg/yt-dlp and
     notarization of helper executables need review).
  3. For the pilot, document configuring explicit paths in Settings /
     `config.toml` and keep features unavailable-with-hint when helpers are
     missing. Note libmpv's own yt-dlp hook may also need an explicit path;
     verify on macOS.

## Signing and notarization plan

Nothing in this repository signs, notarizes, or holds signing secrets. The
draft `packaging/macos/sign-and-notarize.sh` refuses to run without explicit
`Developer ID Application: ...` identity and notarytool keychain profile
values, and requires macOS; it has **not** been executed or verified here.
Real signing requires Helm/owner approval, a Developer ID Application
certificate in the signing machine's keychain, and notarization credentials
stored in a keychain profile (never committed or printed):

```bash
# One-time on the authorized signing Mac, interactive:
xcrun notarytool store-credentials "lumina-notary" \
    --apple-id "<apple-id>" --team-id "<TEAMID>" --password "<app-specific-password>"

# Sign nested dylibs/helpers first, then the app with hardened runtime:
codesign --force --timestamp --options runtime --sign "$IDENTITY" "$APP/Contents/Frameworks/<lib>.dylib"
codesign --force --timestamp --options runtime --entitlements packaging/macos/entitlements.plist \
    --sign "$IDENTITY" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"

# Notarize (zip the app or sign/submit the DMG), wait, staple, assess:
xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait
xcrun stapler staple "$DMG"
spctl --assess --type open --context context:primary-signature -v "$DMG"
# For an app zip (script uses ditto -c -k --keepParent):
xcrun stapler staple "$APP"
xcrun stapler validate "$APP"
spctl --assess --type execute -v "$APP"
```

- Hardened runtime is enabled for the app (`--options runtime`); nested
  dylibs/helper executables are signed with the same identity and timestamp
  before the outer app bundle so `--verify --deep` and notarization see a
  consistent bundle.
- `packaging/macos/entitlements.plist` currently grants only
  `com.apple.security.cs.disable-library-validation`. Rationale: bundled
  libmpv and third-party dylibs/plugins may be signed outside the app's
  Developer ID Team ID; hardened runtime otherwise rejects them. If all
  bundled dylibs are built and signed with the same Team ID and no third-party
  plugins are loaded, remove the entitlement and re-test. App Sandbox is not
  enabled because the app opens arbitrary paths and spawns helper binaries;
  revisit only if App Store distribution is ever considered.
- Gatekeeper acceptance of a notarized DMG/app (including first-launch
  quarantine via a downloaded DMG) must be verified by the owner on a real
  Mac; it is unverified here. No release workflow or CI secrets are added in
  this PR.

## Ownership boundaries

| Area | Owner | Notes |
| :--- | :--- | :--- |
| `docs/MACOS.md`, `packaging/macos/**`, `assets/macos/**` | Tiller | Added by this foundation PR; no existing shared files modified. |
| `crates/lumina-platform/src/macos/**` (planned) | Tiller | Self-contained modules; Compass wires `mod`/cfg arms in `src/lib.rs`. |
| `crates/lumina-platform/src/lib.rs`, `Cargo.toml`, shared `ipc.rs`/`power.rs`/`dialog.rs` | Compass | PlatformBridge macOS fields/start/update/shutdown, always-on-top dispatch, error variants, target dependencies; Tiller supplies requests/tests. |
| `crates/lumina-backend-mpv/Cargo.toml`, `src/lib.rs`, `src/engine/**`, `src/frame.rs` | Compass | Add macOS renderer module cfg arm, libmpv build/link support, frame-contract extensions. `src/renderer_macos.rs` (planned) is Tiller-owned. |
| `crates/lumina-app/src/main.rs`, `Cargo.toml` | Compass | macOS app delegate/Apple Event wiring, activation policy, menu bar startup; Tiller may add `crates/lumina-app/src/macos.rs` or `src/platform/macos/**` by agreement. |
| `crates/lumina-core/**` (`HwDecMode::VideoToolbox`, helper-binary lookup, path/URI fixes) | Compass | Shared contract changes requested via Helm; Tiller provides macOS proposals/tests. |
| `crates/lumina-ui/**` | Compass | Shared UI; macOS-specific UX requests go through Helm/Compass. |
| `.github/workflows/**`, `.github/scripts/**` | Compass / Anchor / Helm | No workflow changes in this PR. Cross-platform compile-check workflow is on main via PR #14 (`47a03aa`); any extension of its macOS job (tests/headless-SW) and a future `release-macos.yml` need review/approval; no signing secrets or triggers added here. |
| Certificates, notarization credentials, CI permission/secret changes, new dependencies, Homebrew tap creation, release publication | Helm / owner | Explicit approval gate; not requested or performed in this PR. |

Shared change requests needed for the next slices (for Helm/Compass):

1. Extend the merged cross-platform workflow's macOS `macos-15` job (beyond
   `cargo check --workspace --all-targets --locked`) with macOS unit and
   headless software-renderer tests once the P1/P2 modules need them, with
   any libmpv runtime packages made available on the runner.
2. Add `mod` declarations/cfg dispatch in `crates/lumina-platform/src/lib.rs`
   and any approved native-binding dependencies in its `Cargo.toml` once P1
   modules land.
3. Add `cfg(target_os = "macos")` arm for `renderer_macos` in
   `crates/lumina-backend-mpv/src/lib.rs` and decide libmpv build/link strategy.
4. Add `HwDecMode::VideoToolbox` (and capability query) in
   `crates/lumina-core/src/backend.rs`; extend helper-binary lookup for
   Finder-launched apps.
5. Wire `crates/lumina-app/src/main.rs` to a Tiller-owned macOS platform entry
   point for Apple Events/AppKit lifecycle.
6. Approve future `release-macos.yml` only after owner credentials, bundled
   dependency policy and Homebrew tap decisions are settled.

## Verification levels

Per the Helm ruling, macOS work is verified at three distinct levels. This PR
claims only level (a) for its own artifacts; everything else is explicitly
unverified.

| Level | Scope | How | Status in this PR |
| :--- | :--- | :--- | :--- |
| (a) Linux static/parse checks | Plists/entitlements XML round-trip via python3/plistlib with key/type assertions; `bash -n` (and `shellcheck` if available) on scripts; `build-app.sh` assembly with a dummy executable into a temp output dir; token/substitution checks; no Rust/shared files changed so fmt/clippy/test remain unaffected | Local commands documented in `packaging/macos/README.md` and PR body | **Verified on Linux** (see PR validation evidence); Ruby is absent so cask syntax is unverified; shellcheck availability noted in PR |
| (b) GitHub macOS CI compile/unit/headless-SW | `cargo check/test` on macOS runner, including headless software-renderer playback tests and build-app/build-dmg smoke runs on macOS runner | `.github/workflows/cross-platform.yml` (merged via PR #14, `47a03aa`) currently runs a `macOS compile check` job `cargo check --workspace --all-targets --locked` on `macos-15`; it passed on PR #17 | **Partially verified**: macOS compile check passed on PR #17; macOS unit/headless-SW test execution is still unverified/pending, and scripts `build-dmg.sh`/`sign-and-notarize.sh` require Darwin and were only checked for syntax/help/refusal paths on Linux |
| (c) Owner manual checklist on real Mac | GUI launch, window/Metal rendering, menu bar Show/Hide/play/next/prev/quit, Now Playing and media keys, idle inhibition, always-on-top, Apple Event file open/single instance, `Ipc` CLI forwarding, notifications decision, power actions, VideoToolbox decode, zero-copy Metal/CVPixelBuffer presentation, and Gatekeeper launch of the notarized DMG | Owner hardware checklist (see [macOS verification checklist](#macos-verification-checklist) below) | **Unverified**: no Mac hardware/signing credentials available in this task |

Explicitly unverified items: all macOS compilation/linking; `rfd` dialogs on
macOS; `gpui_platform` window creation and client titlebar behavior on macOS;
`hdiutil` DMG generation; `.icns`/menu bar asset generation; cask Ruby syntax;
code signing, notarization, stapling and Gatekeeper assessment; libmpv
VideoToolbox and Metal/CVPixelBuffer behavior; helper discovery in a
Finder-launched app.

## macOS verification checklist

Owner box-ticking list for level (c) above and the P4 manual sign-off. **All
items below are unverified on Linux** and require owner Mac hardware (plus
owner signing credentials where noted).

> **Current verification limitation:** the owner has no Mac available right
> now. macOS runtime/GPU/media-key/Apple Events/signing/Gatekeeper verification
> and throwaway Mac prototypes are deferred until a Mac is available; CI can
> verify compile + headless SW tests only (the headless SW test job is pending
> Item 71 fixes / PR #32 green), and CI does not validate
> GPU/Metal/VideoToolbox hardware behavior.
>
> **M2 decision:** keep SW + VideoToolbox-copy as the shipping macOS baseline.
> CGL headless OpenGL FBO + double-buffered PBO readback is the next candidate
> macOS GPU renderer but is deferred pending a real-Mac prototype; true
> zero-copy (libmpv `CVPixelBuffer` → `gpui::surface`) is deferred. No GPUI
> patch for v1; SDR BGRA8 first; 4K60 and HDR/10-bit and GPUI forks are out of
> v1 scope pending a later owner decision; CPU PBO readback is acceptable for
> the first macOS GPU renderer.

- **Item 60** (Compass macOS dispatch wiring, PR #30) is **merged on `main`**;
  runtime checks below still await a Mac.
- **Item 61** (Compass UI capability filtering and the agreed fallback for
  unsupported persisted `hwdec` modes) is tracked in **PR #46**.
- **Planned / deferred** marks work with no implementation on `main` yet;
  verify it only once the implementation lands.

`HwDecMode::VideoToolbox` (`videotoolbox-copy` in libmpv) and the static
`PlaybackBackend::hwdec_capabilities()` query are on `main`; the Item 61 UI
capability-filtering wiring is tracked in PR #46, and every macOS runtime
result below remains pending.

### M1 — hardware decode and renderer runtime (owner Mac; UNVERIFIED on Linux)

- [ ] Build and launch the macOS app with Item 60 dispatch wiring on `main`;
  confirm the renderer baseline remains Software (`SW`) with correct video
  frames/playback under both `LUMINA_RENDERER=sw` and the default launch (no
  env override). Record the renderer shown in Media Info and the `I`
  diagnostics overlay.
- [ ] Verify libmpv `hwdec-current` is reported in the UI Media Info dialog
  (`Ctrl+I`) and that the title-bar badge reflects the actual decode state, not
  only the requested mode.
- [ ] `--hwdec videotoolbox` (alias of `VideoToolbox`, maps to
  `videotoolbox-copy`): confirm expected `hwdec-current`
  (`videotoolbox-copy` or libmpv-reported `videotoolbox`) and correct
  frames/playback.
- [ ] `--hwdec videotoolbox-copy`: confirm expected VideoToolbox
  `hwdec-current` and correct playback (seek, pause/resume, resize/fullscreen).
- [ ] `--hwdec auto-safe`: confirm VideoToolbox (`videotoolbox-copy` or
  `videotoolbox`) on supported hardware, clean software fallback (`no`) when
  unavailable, and correct playback either way.
- [ ] `--hwdec off`: confirm `hwdec-current=no` and correct playback.
- [ ] `config.toml` `hwdec = "videotoolbox"` / `"auto-safe"` / `"off"` and
  Settings → Video selection persist and produce the same observed
  `hwdec-current` values as the CLI equivalents.
- [ ] Confirm `AutoSafe` with the SW renderer on macOS either selects
  VideoToolbox copy-back or falls back cleanly without broken/black frames;
  record the observed libmpv log lines and `hwdec-current`.
- [ ] VideoToolbox unavailable (VM/unsupported hardware or decoder disabled):
  `AutoSafe` falls back to software (`hwdec-current=no`) and stays playable; an
  explicit VideoToolbox mode fails gracefully or falls back per the chosen
  policy without hanging, crashing or corrupting frames.
- [ ] Verify the title-bar badge and Media Info dialog show correct requested
  vs current values, including fallback (for example requested `videotoolbox`
  with current `no` shows the `SW` badge and active `no`; the `I` overlay shows
  requested and active separately).
- [ ] **[Item 61]** Confirm only supported modes appear in the title-bar
  hardware-decoding menu, Settings → Video and settings profiles on macOS
  (`AutoSafe`, `VideoToolbox`, `Off` under v1 static reporting), and that an
  unsupported persisted config mode (for example `vaapi`, `nvdec`, `vulkan`)
  takes the agreed fallback and remains playable.

> **v1 probe decision:** `hwdec_capabilities()` is static cfg reporting
> (`[AutoSafe, VideoToolbox, Off]` on macOS) plus `AutoSafe` libmpv fallback; a
> runtime VideoToolbox availability probe is deferred/optional unless the owner
> requests it.

### P1 — platform bridge (owner Mac; UNVERIFIED on Linux)

- [ ] **[Item 60] Now Playing / media keys:** with a tagged local file (title,
  artist, album, artwork), confirm Control Center/Now Playing and media keys
  cover play, pause, toggle, next, previous and seek (including track-scoped
  position), elapsed/rate updates, and that stop/idle/shutdown clears Now
  Playing and unregisters handlers without leaks or double-firing.
- [ ] **[Item 60] Idle inhibition:** while playing a loaded source, confirm the
  `PreventUserIdleDisplaySleep` IOPMAssertion is held (`pmset -g assertions`);
  pause/stop/EOF/idle/shutdown releases it; an assertion failure logs and
  playback continues.
- [ ] **[Item 60] Always-on-top:** confirm pin sets floating `NSWindow.level`,
  unpin restores normal level, fullscreen/Spaces behavior is sane, window
  recreation re-applies state, and unavailable windows return
  `AlwaysOnTopOutcome::Unsupported` without breaking the UI.
- [ ] **[Item 60] Apple Events / file open:** open associated media from Finder,
  Open With, `open -a`, and drag onto the dock icon; confirm paths/`file://`
  URLs open in the app and raise the window, `CFBundleDocumentTypes`
  extensions/roles match `lumina-core`, subtitle behavior is recorded, and
  launch flags are not forwarded.
- [ ] **Single instance / IPC:** from a terminal, `lumina-player <file>`
  forwards to the running primary over the Unix socket (`LUMINA_SOCKET`
  override and default per-UID temp-dir socket), `--enqueue` appends, secondary
  `--hwdec`/`--software-render` are rejected, `LUMINA_NO_IPC=1` runs standalone,
  and stale-socket/graceful-exit cleanup works.
- [ ] **[Item 60] Single instance / LaunchServices:** a second Finder/`open`
  launch routes the Apple Event to the existing instance rather than spawning
  an unsafe second owner; reopen/dock-click raises the window as agreed.
- [ ] **Menu bar (`NSStatusItem`, planned):** once implemented and wired,
  verify Show/Hide, Play/Pause, Next, Previous, Quit, localized labels, template
  icon in light/dark menu bars, main-thread update marshalling, and the agreed
  dock-icon activation policy.
- [ ] **Notifications (deferred):** confirm track changes and startup show no
  notification and request no permission prompt while the no-op
  `notify_track_change` policy stands; re-check only after signed bundle
  identity and permission UX are approved.
- [ ] **Power actions (planned; current non-Linux stubs):** confirm suspend and
  lock screen return clean non-fatal errors without crashing; once native
  implementations land, verify suspend and lock screen on real hardware plus
  denial/error handling.

### Packaging, signing and Gatekeeper (owner Mac; UNVERIFIED on Linux)

- [ ] Build the `.app` on macOS with a real release binary via
  `packaging/macos/build-app.sh`; verify rendered `Info.plist` tokens, bundle
  layout, `.icns`, optional `Contents/Frameworks`, and Finder launch.
- [ ] Helper binaries in a Finder-launched app: verify `[export] ffmpeg_path` /
  `[network] ytdl_path` overrides or discovered locations; clip export, contact
  sheets, embedded subtitle extraction, video probe and yt-dlp resolution work
  or show the unavailable hint; check the libmpv yt-dlp hook path if needed.
- [ ] Build a DMG with `packaging/macos/build-dmg.sh` on macOS: `hdiutil` UDZO
  image mounts, the `/Applications` symlink drag works, and the app launches
  from the mounted image (the draft does not sign or notarize).
- [ ] Signing/notarization/Gatekeeper (owner-approved Developer ID certificate
  and notarytool keychain profile only): `packaging/macos/sign-and-notarize.sh`
  signs nested dylibs/helpers first, applies hardened runtime and
  entitlements, passes `codesign --verify --deep --strict --verbose=2`,
  notarytool submission/staple validation and `spctl --assess`; first launch of
  the downloaded/quarantined DMG on a clean Mac passes Gatekeeper; record
  whether `disable-library-validation` is still required.

## Open questions

1. Minimum macOS version: `13.0` placeholder — confirm owner support floor
   against GPUI 0.3/Metal requirements and libmpv/FFmpeg deployment targets.
2. Universal (`arm64` + `x86_64`) or arm64-first for the pilot/release? Who
   owns testing on Intel Macs?
3. Bundle libmpv (+ codec dylibs) in `Contents/Frameworks` with rpath rewrite
   and LGPL/GPL notices, or depend on Homebrew `libmpv` for the pilot? Which
   libmpv build/version is the redistribution baseline?
4. Bundling `ffmpeg`/`yt-dlp` in `Contents/Helpers` vs shared core probing of
   standard macOS locations vs explicit config paths only. Licensing, size,
   update cadence and notarization of helper binaries need owner review.
5. Notifications via `UNUserNotificationCenter`: defer until signed bundle and
   user-permission UX are approved, or implement with first-use prompt?
6. Homebrew cask/tap: tap repository name/ownership (e.g. `ethanffu/tap`?) and
   who updates casks on release; release workflow approval and secrets.
7. Single-instance routing: rely on LaunchServices single-instance + Apple
   Events, keep Unix socket IPC for CLI, or both? Should closing the last
   window keep the app alive in the menu bar?
8. Signing/notarization ownership: who runs the signing Mac, holds the
   Developer ID cert and notarytool keychain profile, and which CI
   secrets/permissions (if any) are approved for `release-macos.yml`?
9. Whether to keep `disable-library-validation` after all bundled dylibs are
   signed with the same Team ID; whether App Sandbox is permanently out of
   scope.
10. Renderer bridge design details: libmpv render API choice, GPUI 0.3 Metal
    surface integration, CVPixelBuffer/IOSurface lifetime and HDR/color
    handling; confirm before writing `renderer_macos.rs`.
11. Whether `CFBundleDocumentTypes` subtitle/playlist groups should stay
    `Alternate`/`Viewer` or be adjusted after LaunchServices testing; whether
    `LSMultipleInstancesProhibited` should be set.

## Proposed next slices

- **P0 — compile baseline and CI**: the cross-platform compile-check workflow
  is merged on main (`47a03aa`) and its macOS `cargo check` job passed on this
  PR; extend that job with macOS unit/headless software-renderer tests and
  libmpv runtime availability as needed, and fix any non-Linux cfg/build
  failures via Compass-owned files. Smoke-test `build-app.sh` (with a real
  macOS binary) and `build-dmg.sh` on a macOS runner; owner confirms min macOS
  version and arch strategy.
- **P1 — platform bridge**: add Tiller-owned pure-Rust mapping/state modules
  under `crates/lumina-platform/src/macos/**` with Linux-unit-testable logic;
  request Compass wiring in `lumina-platform/src/lib.rs` and an approved
  dependency/FFI approach; implement menu bar (`NSStatusItem`), Now Playing +
  `MPRemoteCommandCenter`, `IOPMAssertion` idle inhibition, always-on-top
  `NSWindow.level`, Apple Event file-open + existing Unix socket IPC, and
  decide/defer notifications and power actions. Add a macOS manual test
  checklist and CI unit coverage for pure parts.
- **P2 — renderer and hardware decode**: request `HwDecMode::VideoToolbox`
  contract change via Helm/Compass; verify the software-renderer +
  `hwdec=auto-safe` baseline on a Mac/CI; then prototype
  `crates/lumina-backend-mpv/src/renderer_macos.rs` with
  `CVPixelBuffer`/Metal zero-copy per `docs/ARCHITECTURE.md`, including
  frame-lifetime tests and the GPU-image `drop_image` invariant.
- **P3 — bundle, sign and release**: resolve libmpv/helper bundling policy;
  implement macOS-only rpath/install-name packaging, icon generation, real
  `build-app.sh`/`build-dmg.sh` verification on macOS; owner provisions
  Developer ID cert and notarytool profile, verifies `sign-and-notarize.sh`
  against Apple's service and Gatekeeper on a clean Mac; then request approval
  for `release-macos.yml` and Homebrew cask/tap publication.
- **P4 — UX polish and verification**: menu bar template icons/activation
  policy, file associations and `application:openURLs:` polish, downmix/key
  shortcut/Now Playing artwork polish, notification and power-action UX,
  macOS-specific window chrome/fullscreen/Spaces behavior, and owner manual
  checklist sign-off ([macOS verification checklist](#macos-verification-checklist)).

## References

- `crates/lumina-platform/src/lib.rs` — `PlatformBridge`, `PlatformCommand`,
  `PlatformError`, Linux-only module gates, non-Linux stubs.
- `crates/lumina-platform/src/ipc.rs` — shared `IpcRequest`, Unix socket
  transport and non-Unix stubs.
- `crates/lumina-platform/src/power.rs` — `PowerAction` and non-Linux error
  stubs.
- `crates/lumina-platform/src/dialog.rs` — `rfd` dialogs and extension-based
  filters.
- `crates/lumina-core/src/playlist.rs` — extension constants.
- `crates/lumina-core/src/backend.rs` — `PlaybackBackend`, `HwDecMode`,
  `PlaybackCommand`/`PlaybackEvent`.
- `crates/lumina-core/src/config.rs` — `config_dir`/`data_dir` and
  `ffmpeg_path`/`ytdl_path` settings.
- `crates/lumina-backend-mpv/src/lib.rs`, `src/engine/mod.rs` — renderer
  gating and software fallback.
- `crates/lumina-app/src/main.rs`, `Cargo.toml` — startup wiring and
  target-gated `gpui_platform`.
- `docs/ARCHITECTURE.md`, `docs/OWNERSHIP.md`, `docs/TESTING.md`,
  `docs/PACKAGING.md`.
- `packaging/macos/README.md`, `packaging/macos/Info.plist`,
  `packaging/macos/entitlements.plist`, `assets/macos/README.md`.
