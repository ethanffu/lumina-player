# macOS platform plan

Status: current macOS status/verification refresh (2026-12-18, `main`
`4143662`; the PR #71 packaging/release skeleton is merged and Item 116 adds
the P1 acceptance matrix/manual runbook, the resolved lowercase macOS bundle
identifier and local static/documentation consistency checks. Verify with
`git fetch origin && git log --oneline -1 origin/main` in case `main` has
advanced since this refresh).

The macOS platform foundation is merged on `main`:

- PR #17 — initial macOS plan plus `packaging/macos/**` and `assets/macos/**`
  skeleton.
- PR #20 — pure-Rust macOS decision modules under
  `crates/lumina-platform/src/macos/**`.
- PR #23 (`be31bc6`) — target-gated `objc2*` dependencies,
  `HwDecMode::VideoToolbox`, the static `PlaybackBackend::hwdec_capabilities()`
  query and PATH-independent helper lookup.
- PR #27 (`40ee13a`) — native adapters (`now_playing_native`,
  `idle_inhibit_native`, `always_on_top_native`) and
  `crates/lumina-app/src/macos.rs` open-URL/reopen hooks.
- PR #30 (`cdd62c3`) — Compass macOS dispatch wiring in
  `crates/lumina-platform/src/lib.rs` and startup/install wiring in
  `crates/lumina-app/src/main.rs`.
- PR #32 (`6b12114`) — macOS CI job extended with Homebrew `mpv`/`ffmpeg` and
  headless software-renderer tests.
- PR #33 (`686e6b8`) — owner verification checklist added to this document.
- PR #46 (`0159ea1`) — `HwDecCapabilities` filtering in the UI, controller,
  config normalization and snapshot; unsupported persisted `hwdec` modes are
  normalized/resolved.
- PR #71 (`10bbbdb`) — macOS packaging and unsigned release skeleton
  (`packaging/macos/**`, `docs/MACOS.md`, `.github/workflows/release-macos.yml`
  from `3ee8474`).
- Latest `main` head verified for this refresh: `4143662` (PR #88 merge); the
  `Cross-platform compile` run for that push passed all jobs (Windows compile,
  macOS compile check + headless SW tests, iOS simulator build, Windows platform
  tests).

Implemented on `main` today: Now Playing and media keys, idle inhibition,
always-on-top, Finder/GPUI open-URL/reopen routing, Unix socket IPC, the
VideoToolbox hwdec contract and UI capability filtering, the macOS CI compile +
headless SW test jobs, the unsigned packaging/DMG/cask skeleton and the P1
acceptance matrix/manual runbook with bundle-id/documentation consistency
checks. Still not implemented or deferred: menu bar `NSStatusItem`, macOS
notifications, native suspend/lock-screen actions, a macOS GPU renderer (SW +
VideoToolbox-copy is the shipping baseline), and any signed/notarized release
artifact or release-enabled workflow (only the manually dispatched unsigned
skeleton exists). Interactive macOS runtime behavior (GUI/GPU/Metal,
VideoToolbox hardware decode, media keys, Apple Events/LaunchServices,
playback/track/fullscreen/settings/playlist manual flows, signing/Gatekeeper)
remains **unverified** because the owner has no Mac available; macOS CI
verifies compilation and headless SW tests only and does not validate
GUI/GPU/Metal/VideoToolbox hardware behavior.

Related paths:

- `crates/lumina-platform/src/macos/**` — pure Rust decision modules
  (`now_playing.rs`, `idle_inhibit.rs`, `always_on_top.rs`, `open_file.rs`) and
  macOS-only native adapters (`now_playing_native.rs`,
  `idle_inhibit_native.rs`, `always_on_top_native.rs`), plus the module README.
- `crates/lumina-app/src/macos.rs` — GPUI `on_open_urls`/`on_reopen` startup
  hook.
- `packaging/macos/Info.plist` — bundle metadata template.
- `packaging/macos/entitlements.plist` — hardened-runtime entitlements template.
- `packaging/macos/build-app.sh` — unsigned `.app` layout assembler + plist
  renderer (Linux-runnable; optional macOS `--arch` `lipo` check).
- `packaging/macos/build-dmg.sh` — macOS `hdiutil` UDZO DMG script (unsigned;
  UNVERIFIED).
- `packaging/macos/sign-and-notarize.sh` — owner-only Developer ID
  signing/notarization draft (not called by the workflow).
- `packaging/macos/render-homebrew-cask.sh` — manual owner cask renderer from a
  version and DMG SHA-256 (no network/tap push/secrets).
- `packaging/macos/validate-static.sh` — Linux/macOS static validation used by
  the unsigned workflow.
- `packaging/macos/homebrew/lumina-player.rb.template` — Homebrew cask template
  (not published).
- `.github/workflows/release-macos.yml` — manually dispatched unsigned packaging
  workflow skeleton (SHA-pinned actions; no secrets/signing/release publication).
- `packaging/macos/README.md` — packaging layout, usage and validation notes.
- `assets/macos/README.md` — icon and menu bar asset requirements.
- `docs/OWNERSHIP.md` — Tiller-owned macOS paths and Compass-owned shared paths.
- `docs/ARCHITECTURE.md` — cross-platform roadmap and frame/ownership invariants.

## Current state (2026-12-18, main 4143662; Item 116 P1 acceptance refresh)

- **macOS platform backend is wired.** `crates/lumina-platform/src/lib.rs`
  declares `#[cfg(any(target_os = "macos", test))] pub mod macos;` so the pure
  decision modules compile and run their unit tests on Linux/Windows too, while
  `crates/lumina-platform/src/macos/mod.rs` gates the `*_native` submodules to
  `target_os = "macos"`. `PlatformBridge` has macOS-gated fields
  (`macos_native`, `macos_idle`, `macos_epoch`), macOS `start_with_channel`,
  `update` and `shutdown` arms, and a macOS `set_always_on_top` wrapper
  delegating to `macos::always_on_top_native::set_always_on_top` (PR #30).
- **Native integration adapters (PR #27/#30).** `now_playing_native.rs`
  publishes/clears `MPNowPlayingInfoCenter` and registers
  `MPRemoteCommandCenter` handlers (play, pause, toggle, next, previous,
  changePlaybackPosition, skip forward/backward); `idle_inhibit_native.rs`
  owns an `IOPMAssertionCreateWithName("PreventUserIdleDisplaySleep")`
  lifetime; `always_on_top_native.rs` applies `NSWindow.level` through the
  window's `RawWindowHandle::AppKit` handle. `PlatformBridge::start_with_channel`
  registers remote commands and creates the idle adapter; `update` maps
  snapshots to `NowPlayingState`/idle input; `shutdown`/`Drop` clears Now
  Playing, unregisters command targets and releases the assertion.
- **App open/reopen hooks are wired.** `crates/lumina-app/src/main.rs` declares
  `#[cfg(target_os = "macos")] mod macos;` and calls
  `macos::install(&app, macos_platform_sender)` before `Application::run`.
  `crates/lumina-app/src/macos.rs` uses GPUI's public `Application::on_open_urls`
  and `Application::on_reopen` because GPUI owns `NSApplicationDelegate` on
  macOS (the legacy `application:openFiles:` method is not used when GPUI's
  `application:openURLs:` implementation is present). Open inputs are routed
  through `lumina_platform::macos::open_file::route_open_inputs` into
  `PlatformCommand::OpenPaths { paths, enqueue: false }` then
  `PlatformCommand::Raise`; reopen sends `Raise` only. GPUI sets the regular
  activation policy; `macos.rs` does not change it.
- **Still stubs/no-ops on macOS.** Menu bar `NSStatusItem` is **not
  implemented** yet (the `NSStatusBar`/`NSStatusBarButton`/`NSStatusItem`
  features are present in `crates/lumina-platform/Cargo.toml` for future use,
  but no status-item code exists). Track-change notifications remain a no-op:
  `PlatformBridge::notify_track_change` has only Linux/Windows arms, so macOS
  falls through to `let _ = (...)` without prompting or notifying.
  `crates/lumina-platform/src/power.rs` returns non-fatal
  `PlatformError::Other("... is not supported on this platform")` for suspend
  and lock screen on macOS. `watch_library_folders` is a no-op and
  `tray_watcher_active` returns `false` on macOS (the `watcher`/`tray` modules
  are still Linux-only). Menu bar, notifications and power actions are planned
  or deferred per the sections below.
- **IPC is available on macOS.** `crates/lumina-platform/src/ipc.rs` compiles
  on all Unix targets (`cfg(all(unix, not(target_env = "ohos")))`), so macOS
  uses the same `IpcRequest` protocol and Unix-domain-socket transport. The
  default socket is `$LUMINA_SOCKET`, else
  `$XDG_RUNTIME_DIR/lumina-player.sock`, else an owner-only per-UID directory
  under the temporary directory. `lumina-app/src/main.rs` wires the shared
  `IpcServer` for every target, rejects forwarded `--hwdec`/`--software-render`
  launch flags while another instance is running, and supports
  `LUMINA_NO_IPC=1`.
- **Dialogs and dialogs filters are platform-neutral.** `dialog.rs` uses
  `rfd`, which selects native panels on macOS. `DialogLabels` and the file
  filters built from `MEDIA_EXTENSIONS`, `PLAYLIST_EXTENSIONS` and
  `SUBTITLE_EXTENSIONS` are platform-neutral.
- **Renderer is still software-only on macOS.** `crates/lumina-backend-mpv/src/lib.rs`
  gates `renderer_egl` to Linux desktop
  (`cfg(all(target_os = "linux", not(target_env = "ohos")))`). On every other
  target, including macOS, `engine/mod.rs` `create_renderer` selects
  `SwRenderer` (`MPV_RENDER_API_TYPE_SW`) directly and `RendererKind::Software`
  is reported. There is no `crates/lumina-backend-mpv/src/renderer_macos.rs`
  on `main`; the Linux desktop path keeps EGL/OpenGL FBO + PBO readback with
  `LUMINA_RENDERER=sw` forcing the software fallback.
- **Hardware decode contract is implemented.** `HwDecMode` in
  `crates/lumina-core/src/backend.rs` exposes `AutoSafe`, `VaApi`, `NvDec`,
  `Vulkan`, `VideoToolbox` and `Off`. `VideoToolbox` maps to libmpv
  `videotoolbox-copy` (copy-back is required because the SW renderer cannot read
  GPU-surface frames), parses aliases such as `videotoolbox`,
  `videotoolbox-copy`, `vt`, `vtb` and `h264_videotoolbox`, and has badge
  `VT`. `PlaybackBackend::hwdec_capabilities()` has a default
  `[AutoSafe, Off]`; `MpvBackend` overrides it with static cfg-based reporting:
  macOS reports `[AutoSafe, VideoToolbox, Off]` (no runtime VideoToolbox probe
  yet). PR #46 consumes `HwDecCapabilities` in the snapshot, controller, menus,
  Settings -> Video and settings profiles; unsupported persisted modes (for
  example `vaapi`/`nvdec`/`vulkan` on macOS) normalize/resolve to `AutoSafe`.
  Runtime `hwdec-current`/VideoToolbox behavior remains unverified on a Mac.
- **Helper lookup is PATH-independent on macOS.** `crates/lumina-core/src/process.rs`
  probes an explicit configured path first, then the bundled `.app`
  `Contents/Helpers` directory, then `/opt/homebrew/bin`, `/usr/local/bin`,
  `/usr/bin`, `/bin`, and finally `PATH`; a non-empty configured path that does
  not exist still returns `None`. `export.rs` (`detect_ffmpeg_binary`) and
  `stream.rs` (yt-dlp/youtube-dl detection) use this shared lookup (PR #23).
  No helper binaries are bundled for now (owner-approved); explicit
  `export.ffmpeg_path`/`network.ytdl_path` config overrides remain highest
  priority. Finder-launched behavior still needs real-Mac verification.
- **`crates/lumina-core/src/playlist.rs`** defines the extension lists used by
  scanning and dialogs: `VIDEO_EXTENSIONS` (`mp4`, `mkv`, `webm`, `mov`, `avi`,
  `flv`, `ts`, `m4v`), `AUDIO_EXTENSIONS` (`mp3`, `flac`, `wav`, `ogg`, `opus`,
  `m4a`, `aac`, `cue`), `MEDIA_EXTENSIONS` (union of the video and audio
  lists), `PLAYLIST_EXTENSIONS` (`m3u`, `m3u8`) and `SUBTITLE_EXTENSIONS`
  (`srt`, `ass`, `ssa`, `vtt`, `sub`).
- **Target-gated dependencies.** `crates/lumina-app/Cargo.toml` target-gates
  `gpui_platform` Linux features (`wayland`, `x11`) to Linux desktop and uses
  plain `gpui_platform` elsewhere. `crates/lumina-platform/Cargo.toml` declares
  the approved macOS-only `objc2`, `block2`, `objc2-foundation`,
  `objc2-app-kit`, `objc2-media-player`, `objc2-io-kit`, `objc2-core-foundation`
  and `raw-window-handle` dependencies (PR #23). `lumina-backend-mpv` has no
  macOS renderer dependencies yet.
- **CI.** `.github/workflows/ci.yml` runs Linux quality gates on
  `ubuntu-24.04`. `.github/workflows/cross-platform.yml` (PR #14) now has:
  - `Windows compile check` (`cargo check --workspace --all-targets --locked`);
  - `macOS compile check` on `macos-15` (timeout 45m) running
    `cargo check --workspace --all-targets --locked`, installing Homebrew
    `mpv`/`ffmpeg` (`brew list ... || brew install ...` and exporting
    `HOMEBREW_PREFIX`), then `Cargo test headless (macOS)` with
    `LUMINA_RENDERER=sw`, `LIBRARY_PATH=$HOMEBREW_PREFIX/lib` and
    `DYLD_FALLBACK_LIBRARY_PATH=$HOMEBREW_PREFIX/lib` running
    `cargo test -p lumina-platform --locked` and
    `cargo test -p lumina-backend-mpv --locked` (PR #32, merge `6b12114`);
  - `Windows platform tests` (`cargo test -p lumina-platform --tests --locked`).
  At `4143662` the latest `main` `Cross-platform compile` run passed all jobs,
  including the macOS compile check and headless SW test step (the earlier
  `16b31c2` refresh also recorded a passing run). CI does **not** run
  `lumina-app` tests or packaging/DMG/bundle smoke on macOS, and it does not
  validate GPU/Metal/VideoToolbox hardware behavior, GUI or Apple Event
  runtime behavior. (The earlier `e9a98bd` macOS run failed one headless SW
  test, `software_rotation_applies_after_crop_in_source_coordinates`; watch
  for flakiness in the new macOS headless suite.)
- **Packaging files and unsigned release skeleton** (`packaging/macos/**`,
  `assets/macos/**`, `.github/workflows/release-macos.yml`) are Tiller-owned.
  The Item 104 refresh (merged via PR #71, `10bbbdb`) added
  `validate-static.sh`, `render-homebrew-cask.sh`, `build-app.sh --arch`
  (macOS `lipo` architecture check) and `plutil -lint` on the rendered plist,
  aligned stale placeholder wording, and added the manually dispatched
  (`workflow_dispatch`) unsigned `.github/workflows/release-macos.yml` skeleton
  with SHA-pinned actions. The workflow validates packaging metadata, builds
  an unsigned `.app` + DMG (linking Homebrew `mpv` on the runner) and uploads
  `lumina-player-macos-unsigned` artifacts; it has no signing/notarization
  steps, secrets, tag trigger, GitHub Release creation or cask/tap publication
  (deferred stages are commented). The workflow has not been dispatched yet, so
  macOS runner packaging/DMG execution remains UNVERIFIED.
  `build-app.sh --frameworks-dir` still only copies top-level dylibs unchanged
  and does not rewrite install names/rpaths or sign; no signing secrets are
  present. Item 116 resolves the macOS bundle identifier to lowercase
  `io.github.ethanffu.luminaplayer` in `Info.plist`, the cask zap paths,
  `build-app.sh`/`validate-static.sh` and this document; the Linux desktop app
  id `io.github.ethanffu.LuminaPlayer` remains unchanged for packaging
  compatibility.

## Platform integration plan

The shared shape is Tiller-owned modules under
`crates/lumina-platform/src/macos/**`, dispatched from the existing shared
`PlatformBridge` façade in `crates/lumina-platform/src/lib.rs`. Compass owns
the shared wiring (`mod` declarations, `PlatformBridge` fields/arms,
`PlatformError` additions, target dependencies). The approved macOS-only
dependencies and wiring are now on `main` (PR #23/#27/#30), so the sections
below describe the merged implementation and the remaining planned pieces.

### Now Playing and media keys (implemented on main; runtime unverified)

- **Now Playing**: `now_playing.rs` holds the pure `NowPlayingState`,
  `NowPlayingPublisher`, republish/clear decisions and remote-command mapping;
  `now_playing_native.rs` publishes/clears `MPNowPlayingInfoCenter` and loads
  artwork from the cached local art URL (regular files <= 32 MiB, best effort;
  failures log and publish metadata without artwork). `PlatformBridge::update`
  feeds it playback status, `snapshot_track_identity`, title/artist/album,
  duration, position and rate using the monotonic `macos_epoch` clock; it
  publishes on significant state changes plus periodic refreshes, and clears
  on stop/idle/shutdown.
- **Remote commands**: `NowPlayingBridge::start` registers
  `playCommand`, `pauseCommand`, `togglePlayPauseCommand`,
  `nextTrackCommand`, `previousTrackCommand`, `changePlaybackPositionCommand`,
  `skipForwardCommand` and `skipBackwardCommand` on
  `MPRemoteCommandCenter.sharedCommandCenter()`. Handlers map through the pure
  `map_remote_command` and send `PlatformCommand` values on the shared channel,
  returning `Success`/`CommandFailed`. Skip commands advertise 10/30 second
  intervals and send negative offsets for backward. Track-scoped seeks use
  `SetPositionForTrackMicros` when a track id is known and fall back to legacy
  `SetPositionMicros` otherwise; the UI resolves track positions with
  `track_position_relative_secs`. `changePlaybackPosition` reads the shared
  latest track id.
- **Threading/lifecycle**: construction, `update`, `clear` and `shutdown` are
  expected on the main thread; command handler blocks only lock the track-id
  slot and send on the thread-safe channel. `shutdown`/`Drop` removes all
  command targets. Runtime behavior (Control Center, media keys, artwork,
  seek/track identity, leaks) still needs manual Mac verification; see the
  [macOS verification checklist](#macos-verification-checklist).

### Idle inhibition (implemented on main; runtime unverified)

- `idle_inhibit.rs` implements the idempotent assertion lifecycle state
  machine; `idle_inhibit_native.rs` calls
  `IOPMAssertionCreateWithName(kIOPMAssertionLevelOn,
  "PreventUserIdleDisplaySleep", reason)` and releases the stored assertion id
  on pause, stop, EOF, idle, `shutdown` or `Drop`.
  `input_for_snapshot` maps `Playing + loaded source` to `PlayingMediaLoaded`,
  `Paused` to `Paused`, other statuses to `StoppedOrIdle`; `PlatformBridge::update`
  passes `feature_enabled = true` because no idle-inhibit config toggle exists
  yet (wire a config gate later if one is added). Assertion failures log and
  never abort playback; `IdleInhibitorState::retry` exists for future
  backoff/retry wiring but is not driven periodically by the bridge today.
- `objc2-io-kit` 0.3.2 does not export the `kIOPMAssertionType*` CFString
  constants, so the adapter uses the documented
  `"PreventUserIdleDisplaySleep"` literal (modern replacement for deprecated
  `NoDisplaySleep`). Verify held/released assertions with
  `pmset -g assertions` on a Mac.

### Menu bar (`NSStatusItem`) — planned, not implemented

- `objc2-app-kit` has the `NSStatusBar`/`NSStatusBarButton`/`NSStatusItem`
  features enabled in the macOS target dependency table, but there is no
  status-item/menu-bar module on `main` yet.
- Planned behavior: create an `NSStatusBar.system.statusItem` with an `NSMenu`
  on the main thread once AppKit is initialized. Initial items: **Show/Hide**
  (toggles window visibility via `PlatformCommand::ToggleWindow`),
  **Play/Pause** (`TogglePlayPause`), **Next** (`Next`), **Previous**
  (`Previous`), **Quit** (`Quit`), using the active `TrayLabels`/localized
  strings pushed in `TrayUpdate` (reuse `i18n` labels from `lumina-ui`; do not
  hardcode new user-facing strings outside the catalog).
- Use a monochrome template status image with `setTemplate(true)` so macOS
  adapts it to dark/light menu bars; see `assets/macos/README.md` for exact
  size and alpha requirements. Until reviewed artwork exists, a system symbol
  (SF Symbol / `NSImageNameStatusAvailable`) is an acceptable fallback.
- Menu updates must be marshalled to the main thread; the playback update path
  arrives from the UI loop, not necessarily the AppKit main thread.
- Menu bar availability requires deciding whether the app hides the Dock icon
  (`NSApplicationActivationPolicyAccessory`) like a pure menu bar player or
  remains a regular app. For the pilot, keep the regular app policy (GPUI
  already applies `NSApplicationActivationPolicyRegular`; `macos.rs` leaves it
  unchanged) and add a status item; changing activation policy affects
  window/menu behavior and needs owner UX approval.

### Always-on-top (implemented on main; runtime unverified)

- `always_on_top.rs` holds the pure `AlwaysOnTopState` decision logic;
  `always_on_top_native.rs` locks the module-level state, rejects non-main
  thread calls with `Unsupported`, extracts `NSView` from
  `RawWindowHandle::AppKit` and its `window()` (`NSWindow`), applies
  `NSFloatingWindowLevel` when pinned or `NSNormalWindowLevel` when unpinned,
  and verifies the read-back level (calling `mark_apply_failed` and returning
  `Unsupported` on mismatch). Missing handles/windows or non-AppKit handles
  return `Unsupported(reason)`; `WaylandCompositorManaged` is never produced.
  The shared `AlwaysOnTopOutcome` enum is unchanged. The adapter exposes
  `window_replaced()` for window recreation; confirm on a Mac whether any
  GPUI-recreation path needs to call it beyond the pure tests.
- `PlatformBridge`/`lumina-platform` exposes the macOS
  `set_always_on_top` wrapper; the UI keeps its existing handling of
  `AlwaysOnTopOutcome::Applied`/`WaylandCompositorManaged`/`Unsupported`.
  Validate pin/unpin, fullscreen/Spaces behavior and window recreation on a
  real Mac.

### Single instance and file open (partially implemented; LaunchServices unverified)

- `packaging/macos/Info.plist` declares `CFBundleDocumentTypes` (Video, Audio,
  Playlist and Subtitle groups) matching the `lumina-core` extension constants.
  Finder/LaunchServices file opens arrive through GPUI's
  `application:openURLs:` support, exposed as `Application::on_open_urls`;
  `crates/lumina-app/src/macos.rs::install` registers handlers that route raw
  paths/`file://` URLs through `open_file::route_open_inputs` and inject
  `PlatformCommand::OpenPaths { paths, enqueue: false }` plus `Raise` into the
  shared platform command channel. `Application::on_reopen` routes through the
  same helper with an empty input list and sends `Raise` (GPUI invokes
  `on_reopen` only when no visible windows exist; with visible windows macOS
  itself activates the app). Revisit `ToggleWindow` only with owner UX approval.
- Because GPUI owns `NSApplicationDelegate` and implements `application:openURLs:`
  and `applicationShouldHandleReopen:hasVisibleWindows:`, the legacy
  `application:openFiles:` path is not used and `macos.rs` does not replace the
  delegate. Events are buffered on the unbounded platform command channel
  created before app launch, so early Finder launch events are not dropped.
- **Unix socket IPC** remains available for terminal invocations:
  `lumina-platform/src/ipc.rs` compiles on macOS (`cfg(unix)`), so
  `lumina-player <file>` forwards to the running primary over the Unix socket
  (`LUMINA_SOCKET` override works; without `XDG_RUNTIME_DIR` the socket is in
  an owner-only per-UID temp directory). `--enqueue` is preserved,
  `LUMINA_NO_IPC=1` runs standalone, and launch flags
  (`--hwdec`, `--software-render`) are rejected when forwarding to an existing
  instance and never forwarded by the Apple Event hook
  (`LaunchFlags::none()`). Stale-socket/graceful-exit behavior still needs Mac
  verification.
- Open question: whether `applicationShouldHandleReopen` / dock-click should
  emit `Raise`/`ToggleWindow` (current hook sends `Raise`), whether closing the
  last window should keep the app alive in a future menu bar, and whether
  `LSMultipleInstancesProhibited` should be set in `Info.plist` (not set in
  the draft). LaunchServices routing of a second Finder/`open` launch to the
  existing instance and reopen/dock-click behavior remain unverified on real
  macOS.
- P1-1 audit note (Item 116): because `PlatformCommand::OpenPaths` currently
  always calls `Controller::open_sources`, Finder/CLI opens of `Info.plist`
  Playlist/Subtitle document types are not dispatched to `import_m3u_file` or
  `add_external_subtitle`; only the sidebar import/open dialogs and drag-drop
  route those files. The acceptance runbook records the current behavior as a
  known gap; wiring playlist/subtitle open routing would need a shared
  `lumina-ui`/`lumina-app` change via Helm/Compass.

### Notifications — deferred

- `UNUserNotificationCenter` requires a proper app bundle and explicit user
  authorization; it may also behave differently for unsigned/ad-hoc builds and
  requires a bundle identifier/entitlement strategy and a notification
  delegate on the main thread. Track-change notifications are therefore
  **deferred**: `PlatformBridge::notify_track_change` currently has no macOS
  arm and is a no-op (the existing `desktop_notifications` config defaults to
  false and is not wired to `UNUserNotificationCenter`). Keep this no-op path
  until signing/bundle identity is settled and the owner approves the
  permission prompt UX. Once enabled, map
  `PlatformBridge::notify_track_change(title, artist, album,
  now_playing_fallback, art_url)` to a local notification with title/body and
  optional attachment from the cached artwork; never request permission at
  startup without a user-visible reason. `objc2-user-notifications` is not a
  dependency.

### Power actions — planned/stubs

- `crates/lumina-platform/src/power.rs` exposes `suspend`, `lock_screen`, and
  blocking wrappers; on macOS (like other targets outside Linux/Windows) they
  return clean non-fatal `PlatformError::Other` errors. Implement these behind
  target gates while preserving the same `Result<(), PlatformError>` /
  `PlatformError::Other` contracts and the sleep-timer behavior in the UI:
  - Suspend: IOKit power management (`IOPMSleepSystem` or a documented
    user-space equivalent) with an error result if the call is denied; do not
    shell out silently without checking exit status.
  - Lock screen: a supported login/session API (for example
    `SACLockScreenImmediate` from `login.framework` or an approved
    alternative); verify availability and entitlement/App Store implications on
    real hardware before choosing.
- Neither implementation is on `main`; both need unit coverage of their pure
  argument/result mapping plus manual Mac verification of the stub behavior
  and denial/error handling once native versions land.

## Video bridge plan

### libmpv and hardware decoding

- libmpv is the playback backend on macOS as on Linux. The shipping baseline is
  the existing cross-platform software renderer (`MPV_RENDER_API_TYPE_SW`
  with BGRA8 `VideoFrame`/`FrameExchange`), selected automatically by
  `engine/mod.rs` on macOS. `HwDecMode::AutoSafe` passes libmpv
  `hwdec=auto-safe`; `HwDecMode::VideoToolbox` maps to libmpv
  `videotoolbox-copy` (copy-back is required for the SW renderer to read
  frames) and `HwDecMode::Off` maps to `no`. `MpvBackend` reports static
  cfg-based capabilities: `[AutoSafe, VideoToolbox, Off]` on macOS (no runtime
  availability probe yet); `AutoSafe` relies on libmpv's fallback when no GPU
  decoder is usable. Explicit `hwdec-current` values, VideoToolbox hardware
  decode and the exact libmpv build link behavior must still be confirmed on a
  Mac / real hardware.
- `HwDecCapabilities` and `PlaybackBackend::hwdec_capabilities()` are on
  `main` (PR #23); the snapshot carries `hwdec_requested` and
  `hwdec_capabilities`, and the controller/config/UI filter menus, Settings ->
  Video and settings profiles to supported modes and normalize/resolve
  unsupported persisted modes to `AutoSafe` (PR #46). A runtime VideoToolbox
  availability probe remains deferred/optional; the v1 decision is static
  reporting plus `AutoSafe` libmpv fallback. Runtime checks are tracked in the
  [macOS verification checklist](#macos-verification-checklist).
- Build/link considerations: `libmpv2`/`libmpv2-sys` emits `rustc-link-lib=mpv`
  and needs libmpv headers/a linkable `libmpv.dylib`. On the macOS CI runner
  Homebrew `mpv` and `ffmpeg` are installed and `LIBRARY_PATH` /
  `DYLD_FALLBACK_LIBRARY_PATH` point at `$HOMEBREW_PREFIX/lib` for the
  headless SW tests; the compile check and that test step passed on `main` at
  `4143662`. For development/CI, Homebrew mpv is the approved convenience
  path; for release, owner-approved distribution bundles a pinned libmpv plus
  non-system codec dylibs in `Contents/Frameworks` with install_name/rpath
  rewrite, signing and LGPL/GPL notices (see Packaging plan). Exact release
  link/run behavior and the pinned libmpv build remain to be verified on macOS.

### Renderer plan and M2 decision

- **Owner decision (2026-12-18, Item 46 e490):** keep SW + VideoToolbox-copy
  as the shipping macOS baseline. Evaluate CGL headless OpenGL FBO +
  double-buffered PBO readback as the next macOS GPU renderer, but it is
  **deferred** pending a real-Mac prototype. True zero-copy (libmpv
  `CVPixelBuffer` -> `gpui::surface()`) is **deferred** (not feasible for v1
  per the M2 research). No GPUI patch for v1; SDR BGRA8 first; 4K60 and
  HDR/10-bit and GPUI forks are out of v1 scope pending a later owner
  decision; CPU PBO readback is acceptable for the first macOS GPU renderer.
- The `docs/ARCHITECTURE.md` roadmap currently lists macOS video presentation
  as `CVPixelBuffer` -> `gpui::surface()` zero-copy; that is the long-term
  direction only, superseded for v1 by the M2 decision above.
- Planned Tiller-owned future module:
  `crates/lumina-backend-mpv/src/renderer_macos.rs` does **not** exist yet.
  If/when a macOS GPU renderer is approved, Compass would add the
  `cfg(target_os = "macos")` module declaration and target dependencies in
  `crates/lumina-backend-mpv/src/lib.rs`/`Cargo.toml`, plus a macOS
  `RendererKind` variant/arms in `engine/mod.rs` while keeping `SwRenderer` as
  the fallback. Exact CGL/OpenGL or Metal/CVPixelBuffer render API choice,
  GPUI 0.3 surface integration, color management/HDR handling and frame
  lifetime rules must be surveyed on a real Mac before implementation; keep
  the `drop_image` invariant for any replaced GPU image.
- Until that lands, the software `MPV_RENDER_API_TYPE_SW` path remains the
  supported baseline. The current shared contracts (`FrameExchange`,
  `VideoFrame`, `PixelFormat` in `crates/lumina-backend-mpv/src/frame.rs`,
  with only `Bgra8`) are sufficient for the baseline; a future GPU path would
  need a Compass-approved contract extension (for example an
  IOSurface/Metal frame handle or a renderer-private bridge) rather than
  changing `lumina-ui` ad hoc.
- Verification split: Linux static/compile checks and pure-Rust tests cover
  non-macOS code and macOS decision modules; macOS CI verifies compilation and
  headless SW tests. Not verified by CI or Linux: GPU/CGL/Metal/PBO rendering,
  VideoToolbox decode hardware behavior, HDR/color, resize/occlusion behavior,
  GPU memory stability and performance; those require owner Mac hardware and
  the deferred prototype, plus interactive GUI validation.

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
plist, refuses placeholder leftovers, optionally checks binary architectures
with `lipo` on macOS (`--arch arm64|x86_64|universal`), runs `plutil -lint` when
available, and never signs or notarizes. It is Linux-runnable so bundle assembly
can be checked in CI; it warns on non-Darwin that macOS validation/launch was
not performed.

### `Info.plist` template and placeholders

`packaging/macos/Info.plist` is a valid XML property list with three tokens:

| Token | Key | Source / default |
| :--- | :--- | :--- |
| `@@VERSION@@` | `CFBundleShortVersionString` | `[workspace.package] version` in root `Cargo.toml` (currently `0.1.0`), or `--version` |
| `@@BUILD_NUMBER@@` | `CFBundleVersion` | `--build-number` / `LUMINA_BUILD_NUMBER` (default `1`); CI should pass a monotonic numeric value |
| `@@MIN_MACOS@@` | `LSMinimumSystemVersion` | `--min-macos` / `LUMINA_MIN_MACOS`; owner-approved default `13.0` (verify on CI/real Mac; raise to `14.0` only if needed) |

Key decisions in the template:

- Bundle identifier `io.github.ethanffu.luminaplayer` (Helm/owner decision
  2026-12-18, Item 116), executable `lumina-player`, name/display name
  `Lumina Player`, package type `APPL`, icon file `LuminaPlayer`, principal
  class `NSApplication`, `NSHighResolutionCapable` true, category
  `public.app-category.video`, Apache-2.0 copyright string. The Linux desktop
  app id `io.github.ethanffu.LuminaPlayer` remains unchanged for packaging
  compatibility; shared Linux assets/READMEs and Linux platform ids continue to
  use that mixed-case id by design.
- Minimum OS `13.0` is the owner-approved default. Verify it against
  GPUI/Metal and the libmpv/FFmpeg deployment targets on CI/real hardware and
  raise to `14.0` only if required; changing it is a one-line token/argument
  change. The stale "placeholder" wording in `Info.plist` and the packaging
  README has been aligned with the approved default; verifying the deployment
  target against GPUI/libmpv still awaits a real Mac. The macOS bundle id uses
  the lowercase root package identifier `io.github.ethanffu.luminaplayer` per
  the Helm/owner decision (2026-12-18) recorded in `docs/OWNERSHIP.md`; the
  mixed-case `io.github.ethanffu.LuminaPlayer` stays accurate only as the Linux
  desktop app id / shared packaging identifier. The shared runtime
  `app_id` string in `crates/lumina-app/src/main.rs` is outside Tiller scope
  and remains mixed-case; harmonizing it would be a separate Compass/Helm
  request and is not required for the macOS bundle identifier.
- `CFBundleDocumentTypes` declares separate Video, Audio, Playlist and
  Subtitle groups with `CFBundleTypeRole = Viewer` and
  `LSHandlerRank = Alternate` (the player should not forcibly steal the
  system default handler from QuickTime/mpv). Extensions mirror
  `crates/lumina-core/src/playlist.rs` exactly; Video/Audio also declare
  `LSItemContentTypes` `public.movie`/`public.audio`. The subtitle group is
  included because core discovers external subtitles, though its runtime
  open-as-media behavior still needs testing; revisit roles/ranks after real
  LaunchServices testing. Known P1-1 gap: `PlatformCommand::OpenPaths` currently
  routes every open input through `Controller::open_sources`, so a Finder/CLI
  open of an `.m3u`/`.m3u8` playlist or standalone subtitle file is not routed
  to `import_m3u_file`/`add_external_subtitle`; those document types work only
  through the sidebar import/open dialogs and drag-and-drop. See the P1
  acceptance matrix/runbook for the manual check and follow-up request.
- `NSAppleEventsUsageDescription` is intentionally **omitted**: receiving open
  document Apple Events from Finder/LaunchServices does not require it; it is
  only needed if the app sends Apple Events to other applications. Add it
  alongside any future scripting/automation feature.
- No `CFBundleURLTypes` are declared because no custom URL scheme exists yet.
- `LSEnvironment` is not used to inject a PATH; helper discovery is handled by
  the shared core lookup described below.

### Universal binary vs arm64-first

- **Owner-approved distribution default: arm64-first pilot** to reduce
  build/link complexity on Apple Silicon and the `macos-15` runner; a universal
  (`arm64` + `x86_64`) build can be added later if Intel support is required.
  Intel Macs are unsupported during the arm64-only pilot.
- If universal is revisited later, build both Rust targets on macOS and combine
  with `lipo` (or an equivalent approved toolchain), place the universal binary
  at `Contents/MacOS/lumina-player`, and make any bundled libmpv/FFmpeg dylibs
  match both architectures. Neither arm64-only nor universal has been built or
  verified on a Mac yet; the unsigned workflow prints `lipo -archs` for the built
  binary and `build-app.sh --arch` can enforce `arm64`/`x86_64`/`universal` on
  macOS, but the skeleton does not assume a universal build (arm64-first pilot).

### Bundling libmpv and rpath

- **Owner-approved release default:** release bundles pin libmpv and the
  required non-system codec dylibs inside `Contents/Frameworks/`, rewrite
  install names/rpaths with `install_name_tool` (`@executable_path/../Frameworks`,
  each dylib's `-id` and dependent paths), sign all nested dylibs first, and
  ship LGPL/GPL notices plus corresponding-source information analogous to the
  Linux AppImage notes in `docs/PACKAGING.md`. This keeps the app self-contained
  for ordinary users and Gatekeeper/notarization review. The exact Homebrew or
  upstream libmpv build/version to pin still needs to be selected and verified.
- Homebrew `mpv` is approved for development and CI only (the macOS CI job
  installs Homebrew `mpv`/`ffmpeg`); linking against `/opt/homebrew` (arm64)
  or `/usr/local` (Intel) rpaths is not suitable for signed/notarized release
  artifacts because it breaks on machines without Homebrew or with different
  prefixes.
- `build-app.sh --frameworks-dir DIR` currently only copies top-level `*.dylib`
  files unchanged to make layout/signing scripts testable; it does not rewrite
  install names or add rpaths. The macOS-only bundling/rpath steps are still
  future packaging work.

### DMG and Homebrew cask

- `packaging/macos/build-dmg.sh` stages `Lumina Player.app` plus an
  `/Applications` symlink, calls `hdiutil create -format UDZO` and verifies the
  image with `hdiutil verify`; it errors clearly on non-Darwin, supports
  `--help`, and does not sign or notarize. DMG creation/mount remains
  **UNVERIFIED** until run on macOS. Custom volume icon/background layout is
  deferred.
- `packaging/macos/homebrew/lumina-player.rb.template` is a cask draft with
  `@@VERSION@@`, `@@DMG_URL@@` and `@@SHA256@@` placeholders, `desc`,
  `homepage`, `app "Lumina Player.app"` and a `zap` stanza. **Owner-approved
  sequencing:** publish a Homebrew cask/tap only after the first
  signed-and-notarized DMG exists. Publishing still requires the owner to
  choose/create a tap or tap repository and approve publication; no tap,
  release secrets or tap-push workflow are on `main`. Cask path entries in `zap`
  should be checked against the actual `directories` crate paths on macOS and
  adjusted when verified.
- **Manual cask preparation (owner step):** after a signed-and-notarized DMG
  exists, render the cask locally with
  `packaging/macos/render-homebrew-cask.sh --version <version> --dmg <dmg>` (or
  `--sha256 <hex>`; optional `--url`/`--out`, stdout by default). The script
  performs no network access, signing, upload, tap creation or tap push, rejects
  leftover `@@` tokens and validates Ruby syntax with `ruby -c` when Ruby is
  available. Rendered output is not committed or published by this script.

### Unsigned release workflow skeleton (`release-macos.yml`)

- `.github/workflows/release-macos.yml` is a Tiller-owned, manually dispatched
  (`workflow_dispatch`) unsigned packaging skeleton. The tag trigger is
  commented/deferred; the workflow creates no GitHub Release, pushes no tag and
  uses no secrets, signing or notarization steps. Actions are SHA-pinned
  consistent with the other repo workflows and permissions are `contents: read`.
- Steps: checkout; `packaging/macos/validate-static.sh`; Anchor-owned
  `.github/scripts/check-release-versions.sh`; stable Rust toolchain +
  `Swatinem/rust-cache`; Homebrew `mpv`/`ffmpeg` (dev/CI-only dependency);
  `cargo build --release --locked -p lumina-app`; `build-app.sh --min-macos
  13.0` (with `plutil -lint` and `lipo -archs` checks); `build-dmg.sh`; `ditto`
  zip of `Lumina Player.app`; `SHA256SUMS`; upload artifact
  `lumina-player-macos-unsigned` containing
  `Lumina_Player-<version>.dmg`, `Lumina_Player-<version>.app.zip` and
  `SHA256SUMS` (retention 14 days).
- Usage: once owner/Helm approval exists, run the workflow manually from GitHub
  Actions ("Release macOS package (unsigned skeleton)" -> Run workflow) on the
  desired branch and download the unsigned artifact; no release publication
  occurs. Do not distribute unsigned artifacts as official releases.
- Verification split: the workflow file is structurally valid (YAML parse,
  action full-SHA regex, no secrets expressions, local referenced paths resolve)
  and its scripts are checked locally on Linux. The workflow has not been
  dispatched on a macOS runner in this environment, so its macOS runner steps
  (linking against Homebrew `mpv`, `hdiutil` DMG creation, artifact contents) are
  **UNVERIFIED** until a manual dispatch runs. Deferred and intentionally absent:
  Developer ID signing/notarization (owner-held credentials;
  `sign-and-notarize.sh` not invoked), pinned libmpv/codec dylib bundling with
  rpath rewrite and LGPL/GPL notices, GitHub Release creation/tag trigger, and
  Homebrew cask/tap publication.

### Helper binaries (`ffmpeg`, `yt-dlp`) and PATH

- Finder-launched apps get a minimal launchd environment, not the user's
  shell `PATH`; `/opt/homebrew/bin` and `/usr/local/bin` are typically absent.
  The shared `lumina-core` lookup now probes deterministic macOS locations:
  explicit configured path -> bundled `.app` `Contents/Helpers` ->
  `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`, `/bin` -> `PATH`
  (`crates/lumina-core/src/process.rs`; PR #23). Both
  `export::detect_ffmpeg_binary` and yt-dlp/youtube-dl detection in `stream.rs`
  use it, so `export.ffmpeg_path` and `network.ytdl_path` stay highest priority
  and clip export, contact sheets, video probing, embedded subtitle extraction
  and yt-dlp resolution can find Homebrew/configured binaries in a
  Finder-launched app.
- **Owner-approved default:** do not bundle helper binaries yet; rely on the
  shared PATH-independent lookup plus explicit config precedence. Bundling
  `ffmpeg`/`yt-dlp` in `Contents/Helpers/` remains a future option that needs
  review of `.app` size, update cadence, license/notice obligations and
  notarization of helper executables. Note libmpv's own yt-dlp hook may also
  need an explicit path; verify Finder-launched behavior on a real Mac.

## Signing and notarization plan

Nothing in this repository signs, notarizes, or holds signing secrets. The
draft `packaging/macos/sign-and-notarize.sh` refuses to run without explicit
`Developer ID Application: ...` identity and notarytool keychain profile
values, and requires macOS; it has **not** been executed or verified here.

**Owner-approved custody:** the owner holds the Developer ID certificate and
the notarytool keychain profile; the first release is produced manually on a
Mac. The unsigned `.github/workflows/release-macos.yml` skeleton is
`workflow_dispatch`-only and contains no signing/notarization steps or
credentials. Enabling signing/notarization in CI, tag triggers and GitHub
Release publication require separate owner/Helm approval; no CI secrets or
signing credentials are configured.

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
  Mac; it is unverified. The unsigned release workflow skeleton contains no
  signing, notarization, release publication or CI secrets.

## Ownership boundaries

| Area | Owner | Notes |
| :--- | :--- | :--- |
| `docs/MACOS.md`, `packaging/macos/**`, `assets/macos/**` | Tiller | Packaging/assets skeleton merged in PR #17; Item 104 refreshed `packaging/macos/**` and `docs/MACOS.md` and added the unsigned `release-macos.yml` skeleton. |
| `crates/lumina-platform/src/macos/**` | Tiller | Pure decision modules merged in PR #20; native adapters merged in PR #27. Self-contained; Compass wires `mod`/cfg arms in `src/lib.rs`. |
| `crates/lumina-platform/src/lib.rs`, `Cargo.toml`, shared `ipc.rs`/`power.rs`/`dialog.rs` | Compass | macOS target dependencies merged PR #23; PlatformBridge macOS fields/start/update/shutdown and always-on-top dispatch merged PR #30. Remaining power/native/helper wiring via requests. |
| `crates/lumina-backend-mpv/Cargo.toml`, `src/lib.rs`, `src/engine/**`, `src/frame.rs` | Compass | SW baseline active on macOS and `platform_hwdec_capabilities()` static reporting on main. Future `renderer_macos.rs` cfg arm/deps (not yet added) and libmpv build/link strategy remain; `src/renderer_macos.rs` (future) is Tiller-owned. |
| `crates/lumina-app/src/main.rs`, `Cargo.toml` | Compass | macOS startup `mod macos`/`macos::install` wiring merged PR #30; `crates/lumina-app/src/macos.rs` (GPUI open/reopen hook) is Tiller-owned and merged PR #27. Menu bar/power/notification startup wiring still future. |
| `crates/lumina-core/**` (`HwDecMode::VideoToolbox`, capability query, helper-binary lookup, path/URI fixes) | Compass | `VideoToolbox`, `HwDecCapabilities::hwdec_capabilities()`, PATH-independent helper lookup merged PR #23; UI/controller/config/snapshot capability filtering merged PR #46. Further shared changes requested via Helm. |
| `crates/lumina-ui/**` | Compass | Shared UI; hwdec capability filtering merged PR #46; macOS-specific UX requests go through Helm/Compass. |
| `.github/workflows/**`, `.github/scripts/**` | Compass / Anchor / Helm | Shared `ci.yml`/`cross-platform.yml`/`ohos.yml`/quality workflows remain Beacon/Compass/Anchor-owned: cross-platform workflow on main via PR #14 (`47a03aa`), macOS job extended via PR #32 (`6b12114`). Tiller-owned `.github/workflows/release-macos.yml` unsigned skeleton added in Item 104 (`workflow_dispatch` only, SHA-pinned actions, no secrets/signing/release publication); shared CI wiring still needs Helm review. |
| Certificates, notarization credentials, CI permission/secret changes, new dependencies, Homebrew tap creation, release publication | Helm / owner | Explicit approval gate; signing custody and first manual release are owner-approved decisions, no secrets/tap/release publication are created yet, and only the unsigned workflow skeleton exists. |

### Shared change status

Completed shared changes on `main`:

1. **macOS CI job extension** — PR #32 (`6b12114`): Homebrew `mpv`/`ffmpeg` install plus headless SW tests for `lumina-platform` and `lumina-backend-mpv`, keeping the workspace compile check.
2. **Platform module/declaration, target deps and dispatch wiring** — PR #23 (`be31bc6`) and PR #30 (`cdd62c3`): `pub mod macos` test gating, `PlatformBridge` macOS fields/start/update/shutdown, always-on-top wrapper, and app startup hook.
3. **Hardware-decode contract and helper lookup** — PR #23 (`be31bc6`): `HwDecMode::VideoToolbox`, `PlaybackBackend::hwdec_capabilities()`, static macOS `[AutoSafe, VideoToolbox, Off]` reporting, and PATH-independent helper lookup. **UI capability filtering** — PR #46 (`0159ea1`): menus/Settings/profiles filtering and unsupported persisted mode normalization/resolution.
4. **macOS app open/reopen hook** — PR #27 (`40ee13a`) and PR #30 (`cdd62c3`): `crates/lumina-app/src/macos.rs`, GPUI `on_open_urls`/`on_reopen` registration and `main.rs` wiring.

Remaining shared change requests (for Helm/Compass):

1. Add the `cfg(target_os = "macos")` arm for `renderer_macos` in
   `crates/lumina-backend-mpv/src/lib.rs`/`engine/mod.rs` and macOS renderer
   target dependencies only if a macOS GPU renderer (for example the deferred
   CGL headless FBO + double-buffered PBO prototype) is approved and
   implemented; SW baseline needs neither.
2. Keep the current cross-platform macOS CI job green; any future extension of
   it (for example `lumina-app` tests or packaging smoke runs inside
   `cross-platform.yml`) still requires Helm/Compass approval. The unsigned
   `release-macos.yml` skeleton exists but has not been dispatched; enabling
   tag triggers, signing/notarization, GitHub Release publication and cask/tap
   publication require owner/Helm approval after credentials, bundled dependency
   policy and Homebrew tap decisions are settled.
3. Supporting shared wiring/deps for remaining UX: menu bar `NSStatusItem`
   needs only already-declared `objc2-app-kit` features plus Tiller/app
   startup wiring; notifications (`objc2-user-notifications`) remain deferred;
   native power actions need approved target-gated implementations in
   `power.rs`/new adapter modules.
4. Any shared `lumina-core`/`lumina-ui` changes for macOS window chrome,
   fullscreen/Spaces, or menu-bar strings go through Helm -> Compass.

## Verification levels

Per the Helm ruling, macOS work is verified at three distinct levels. The
current status is:

| Level | Scope | How | Current status |
| :--- | :--- | :--- | :--- |
| (a) Linux static/parse checks | `packaging/macos/validate-static.sh`: `bash -n` on scripts; plists parsed via `python3`/`plistlib` with key/type assertions (and `plutil -lint` on macOS); document-type extensions checked against `crates/lumina-core/src/playlist.rs`; lowercase macOS bundle id checked in `Info.plist`/cask zap paths/`build-app.sh` and recorded in `docs/MACOS.md`/`packaging/macos/README.md`; P1 acceptance matrix/runbook markers, all six `P1-1`..`P1-6` rows/sections with expected-result/evidence fields checked; cask template render/SHA checks; `release-macos.yml` action full-SHA/no-secrets/reference checks and YAML parse when PyYAML available; `build-app.sh` dummy assembly with rendered Info.plist assertions; pure-Rust macOS decision-module unit tests (`cargo test -p lumina-platform --locked`) via `#[cfg(any(target_os = "macos", test))]` | `packaging/macos/validate-static.sh` (documented in `packaging/macos/README.md`); release workflow also calls it; pure module tests run on Linux/Windows | **Verified on Linux** for the packaging skeleton, unsigned workflow static checks (Item 104/PR #71), bundle-id/P1 documentation checks (Item 116) and pure macOS modules (see PR #17/#20/#23 validation evidence); Ruby is absent locally so rendered cask Ruby syntax is unverified; `shellcheck`/`plutil`/`lipo`/`hdiutil` are unavailable on Linux |
| (b) GitHub macOS CI compile/unit/headless-SW | `cargo check/test` on macOS runner, including headless software-renderer playback tests for `lumina-platform` and `lumina-backend-mpv`; `.github/workflows/release-macos.yml` is a manual `workflow_dispatch` unsigned packaging skeleton (not yet dispatched); no `lumina-app` tests or shared-workflow packaging smoke | `.github/workflows/cross-platform.yml` macOS job on `macos-15` (PR #14, extended by PR #32 `6b12114`): `cargo check --workspace --all-targets --locked`; Homebrew `mpv`/`ffmpeg`; `LUMINA_RENDERER=sw` + `LIBRARY_PATH`/`DYLD_FALLBACK_LIBRARY_PATH=$HOMEBREW_PREFIX/lib` running `cargo test -p lumina-platform --locked` and `cargo test -p lumina-backend-mpv --locked`. `.github/workflows/release-macos.yml` (Item 104/PR #71) statically validates packaging metadata then builds/uploads unsigned `.app` zip + DMG artifacts on `macos-15`; no secrets/signing/release publication | **Verified on macOS CI** (recorded at `main` `4143662`, `Cross-platform compile` run on 2026-12-18): the macOS compile check and headless SW test step passed; re-check the current head run. `lumina-app` tests, `build-app.sh`/`build-dmg.sh` smoke on macOS and GPU/Metal/VideoToolbox hardware behavior remain unverified on CI (`build-dmg.sh`/`sign-and-notarize.sh` were only syntax/help/refusal-checked on Linux). The unsigned `release-macos.yml` skeleton has not been dispatched on a macOS runner, so its packaging/DMG/artifact steps are unverified. The earlier `e9a98bd` run failed one headless rotation test; watch for flakiness. |
| (c) Owner manual checklist on real Mac | P1-1..P1-6 acceptance runbook (open file/URL, playback controls, audio/subtitle track selection, settings persistence, fullscreen, playlist), GUI launch, SW rendering, menu bar Show/Hide/play/next/prev/quit (planned), Now Playing and media keys, idle inhibition, always-on-top, Apple Event file open/single instance/LaunchServices, CLI IPC forwarding, notifications decision, power actions, VideoToolbox decode, deferred CGL/PBO or zero-copy GPU rendering, and Gatekeeper launch of the notarized DMG | Owner hardware checklist and P1 acceptance runbook (see [P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified) and [macOS verification checklist](#macos-verification-checklist) below) | **Unverified/deferred**: owner has no Mac hardware and signing credentials are held by the owner; all runtime checks await a Mac |

Explicitly unverified items: interactive macOS GUI/GPUI window creation and
client titlebar behavior; all P1-1..P1-6 runtime acceptance flows (open
file/URL via CLI/Finder/IPC, playback controls/media keys, audio/subtitle track
selection, settings/window persistence, fullscreen, playlist UI/persistence);
`rfd` dialogs on macOS; VideoToolbox hardware decode and `hwdec-current` values;
Metal/CGL/PBO GPU rendering (deferred) and GPU/color/HDR behavior; menu bar
`NSStatusItem` (not implemented); `UNUserNotificationCenter` notifications
(deferred no-op); native suspend and lock-screen actions (stubs); Apple
Event/LaunchServices routing and reopen/single-instance behavior in a real app
bundle; helper discovery in a Finder-launched app; `hdiutil` DMG generation;
`.icns`/menu bar asset generation; cask Ruby syntax; code signing,
notarization, stapling and Gatekeeper assessment; distribution libmpv/codec
dylib rpath rewriting and linking.


## P1 acceptance matrix (Item 116)

Scope: the six macOS P1 acceptance areas for the pilot. Behavior/code paths
and automated checks below were audited against `main` `4143662` without a
Mac; every runtime/GUI/hardware result stays **UNVERIFIED** until the owner
runs the [P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified)
on real Mac hardware. No row below claims runtime acceptance.

| ID | Area | Actual behavior on `main` (code references) | Automated / static coverage | Runtime status and known gaps |
| :--- | :--- | :--- | :--- | :--- |
| P1-1 | Open file / open URL | CLI `lumina-player [MEDIA]...` opens paths/URLs (`crates/lumina-app/src/main.rs`); relative paths resolve against cwd before IPC; `--enqueue`, `--hwdec`, `--software-render`; single local file opens supported siblings, directory scans direct supported media, CUE expands, missing/unsupported paths show OSD; `file:///` + `file://localhost/` decode, other `scheme://` stays URI; Ctrl+U URL modal + optional yt-dlp playlist resolver (`crates/lumina-ui/src/modals/dialogs.rs`); GPUI `on_open_urls`/`on_reopen` -> `macos::open_file::route_open_inputs` -> `OpenPaths { enqueue: false }` + `Raise`; `Info.plist` declares Video/Audio/Playlist/Subtitle doc types mirroring `lumina-core/playlist.rs`; Unix-socket IPC single-instance forward + launch-flag rejection (`crates/lumina-platform/src/ipc.rs`, `crates/lumina-app/src/main.rs`); `LUMINA_NO_IPC=1` standalone | `packaging/macos/validate-static.sh` checks plist doc types vs core extension constants and lowercase bundle id/cask; `cargo test -p lumina-platform --locked` runs pure `macos::open_file` route/normalization tests and Unix-socket IPC tests (macOS CI/Linux); shared core open/M3U tests run in Linux CI workspace tests; no Finder/LaunchServices/GUI automation | **UNVERIFIED (manual P1-1)**. Known gaps: `PlatformCommand::OpenPaths` routes all inputs to `Controller::open_sources`, so Finder/CLI opens of `.m3u`/`.m3u8` playlists or standalone subtitles are not dispatched to `import_m3u_file`/`add_external_subtitle` (dialogs and drag-drop work); no `CFBundleURLTypes`/custom URL scheme; `LSMultipleInstancesProhibited` not set; stale-socket cleanup/reopen/LaunchServices behavior need a real bundle |
| P1-2 | Playback controls | Shared keymap (`crates/lumina-ui/src/keymap.rs`, `crates/lumina-core/src/config.rs`) defaults: Space play/pause, Left/Right seek +/-5s, Shift+Left/Right +/-30s, Up/Down volume +/-5% (0..150 clamp), M mute, N/P next/previous, Ctrl+Q quit; all rebindable via `[keybindings]`/Settings Shortcuts; stage single-click toggles playback (deferred so double-click only toggles fullscreen), titlebar/HUD/context-menu transport controls, seek bar click/drag; `PlatformCommand`/`MPRemoteCommandCenter` handlers map media-key play/pause/toggle/next/previous/seek/skip +/-10/30s (`crates/lumina-platform/src/macos/now_playing*.rs`) | Shared keymap/controller tests in Linux CI workspace tests; pure `macos::now_playing` mapping tests and idle tests run Linux/macOS CI; macOS CI compile + headless SW `lumina-platform`/`lumina-backend-mpv` tests; no GUI automation | **UNVERIFIED (manual P1-2)**. No native macOS menu bar/`NSStatusItem`; Control Center/media-key behavior unverified; mute is session-only, live speed adjustments are session-only unless saved via Settings, volume updates in-memory and is written on Settings save/clean shutdown |
| P1-3 | Audio / subtitle track selection | HUD Audio menu (`crates/lumina-ui/src/controls/menus.rs`) lists Off + `snapshot.audio_tracks`; Subtitles menu has visibility, prev/next cue, primary/subtitle lists (Off + tracks), secondary bilingual list filtered against primary, delay/scale/position controls, Load external subtitle dialog; `A` cycles audio Off->tracks, `V` cycles primary subtitle, `Shift+V` cycles secondary skipping primary; choosing the same primary/secondary clears the other (`crates/lumina-core/src/state/controller.rs`); Ctrl+Shift+P command palette lists direct track choices; Ctrl+I Media Info lists tracks; sidecar external subtitles auto-discover via libmpv `sub-auto=fuzzy` when `[subtitles] auto_load` (default true); previous audio/subtitle/secondary selections saved in resume entry and restored after MediaLoaded | Shared controller/UI track-menu tests in Linux CI; pure `macos::now_playing` tests Linux/macOS CI; macOS CI compile + headless SW tests; no GUI/libmpv track automation | **UNVERIFIED (manual P1-3)**. Track lists depend on libmpv `TracksUpdated`; embedded multi-track/external sidecar/drag-drop attach behavior and audible switching need real playback; standalone Finder/CLI subtitle open is not wired (P1-1 gap) |
| P1-4 | Settings persistence | `Config` (`crates/lumina-core/src/config.rs`) persisted as atomic-rename TOML `config.toml` (0600 on Unix) under `directories::BaseDirs` (macOS expected `~/Library/Application Support/lumina-player/config.toml`; `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` override); Settings modal validates/saves via `PlaybackController::update_config` and live-applies theme/language/accent/HUD/playback/video/audio/subtitle/network/shortcuts/profiles; quick appearance/stream-quality updates persist immediately; clean `shutdown` saves config; corrupt/invalid config falls back to defaults without overwriting the file and disables that session's persistence path; window width/height saved only on clean shutdown when not fullscreen and clamped on next launch (720..3840 x 440..2160, centered); SQLite `library.db` holds queue/history/saved playlists (fallback in-memory if open fails) | Shared config save/load/validate/window-size tests in Linux CI; `validate-static.sh` checks bundle id/cask/docs consistency; macOS CI compile only (does not run all workspace tests); no GUI persistence automation | **UNVERIFIED (manual P1-4)**. Not implemented: window x/y position, maximized/mini/fullscreen/NSWindow restoration, crash-safe live volume/speed unless saved; invalid config session does not persist changes; `desktop_notifications`, `library_auto_watch` and `close_to_tray` are saved but no-ops/unavailable on macOS today (notifications deferred, watcher/tray not wired, no status item); exact `directories` paths and cask zap paths need real-Mac confirmation |
| P1-5 | Fullscreen | `F` toggles fullscreen, `Esc` exits via `action_exit` priority context menu -> open menu -> fullscreen -> modal -> mini player -> sidebar -> stats; titlebar fullscreen button, context menu checked item, HUD/context menu, double-click video stage/titlebar drag area and command palette all call `window.toggle_fullscreen()` (`crates/lumina-ui/src/player/actions.rs`); toggling fullscreen while in mini mode exits mini first; in fullscreen client resize handles are hidden, custom titlebar/HUD remain overlays when controls are visible; viewport resize is debounced to `PlaybackCommand::ResizeViewport` for the SW renderer; fullscreen state is not persisted (shutdown skips saving size while fullscreen) | Shared keymap/exit-priority/action tests in Linux CI; macOS CI compile + headless SW playback tests only; no macOS GUI/Space/fullscreen automation | **UNVERIFIED (manual P1-5)**. No native macOS menu bar/View menu (not implemented); native GPUI `window.toggle_fullscreen()` behavior, Spaces/fullscreen space, multi-display, titlebar/Dock/menu-bar visibility, SW frame resize/GPU path and restore-on-exit need a real Mac |
| P1-6 | Playlist | Sidebar Playlist tab (`crates/lumina-ui/src/sidebar.rs`, toggled by `L`): Open File/Folder (direct supported media only, non-recursive), Open URL, Save queue as named playlist, Import M3U, Export M3U, repeat cycle, Clear, search filter, A-Z/sort/deduplicate; row click plays index, drag grip reorder when filter empty, up/down move, remove (advancing current or stopping), current highlight; drag-drop files/dirs/playlists/subtitles/lyrics/danmaku (`crates/lumina-ui/src/player/pump.rs`); single local open adds supported siblings, multi-path/open enqueue expands explicit sources; supported types from `lumina-core/playlist.rs` (Video+Audio+CUE, M3U/M3U8 import/export with `#EXTINF`/`#EXTVLCOPT` ranges/relative paths/network URIs, external subtitle sidecars); queue + cursor persisted to SQLite `library.db` on mutations and shutdown, restored at startup without autoplay with Welcome "Last session: <title> — press Space to continue"; named saved playlists/smart playlists persisted in DB | Shared core M3U/queue/saved-playlist tests in Linux CI; `validate-static.sh` doc-type extension match; macOS CI compile + `lumina-platform` tests; no GUI playlist automation | **UNVERIFIED (manual P1-6)**. Finder/CLI open of playlist files is not routed to M3U import (P1-1 gap); folder scan is non-recursive; drag reorder disabled while filter text is non-empty; queue/saved-playlist UI, DB persistence, reorder/remove during playback and M3U export/import need real-Mac run; `library.db` persistence is skipped if the DB cannot open (in-memory fallback) |

## P1 manual verification runbook (owner Mac; UNVERIFIED)

Owner-executed companion to the matrix above. **Do not mark any step passed
from Linux/CI evidence:** every result here requires real Mac hardware, and
all rows start **UNVERIFIED** because the owner has no Mac. Record the build
SHA (`git rev-parse HEAD`), Mac model/macOS version, launch command/env
(`LUMINA_RENDERER`, `--hwdec`, `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR`), and
attach logs/screenshots/file excerpts as evidence. Use isolated config/data
directories when a step mutates settings (`LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR`
or `LUMINA_SOCKET` for IPC tests), and keep a sample set ready: a video with
multiple audio tracks and embedded subtitles, a tagged audio file with artwork,
sidecar `.srt`/`.ass` files, a directory with mixed media/subtitle/playlist
files, and an `.m3u` containing `#EXTINF` and relative paths.

### P1-1 — Open file / open URL

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | From a terminal run `lumina-player "/path/Movie.mkv"` (and once with a relative path from another cwd). | App launches, plays the target, and a single local-file open includes supported media siblings from the same folder in the queue with the target selected. No crash; stdout/stderr logs renderer + `hwdec`. | App screenshot/queue list, launch command, stderr log excerpt, resolved path in playlist. |
| 2 | With one instance running, run `lumina-player --enqueue "/path/a.mp4" "/path/b.flac"`; also test a direct `https://...` URL from CLI. | Secondary forwards over the Unix socket and exits 0; primary appends both items without starting a second backend; multi-path does not scan siblings; URL is passed to libmpv (or shows a clear network/backend error OSD). Record socket path used (`LUMINA_SOCKET`, `$XDG_RUNTIME_DIR`, or per-UID temp dir). | Terminal exit codes/output, queue screenshot, primary log lines, `ls -l` of socket path. |
| 3 | Open a folder (`lumina-player /dir`), a nonexistent path, an unsupported extension, and a `.cue` file. | Folder adds direct supported media in sorted order; missing/unsupported produce the localized OSD message (FileNotFound / UnsupportedMediaFile / NoPlayableMedia) without crashing; CUE expands track ranges. | Screenshots of each OSD/queue and log lines. |
| 4 | Use Finder Open With / `open -a "Lumina Player" "/path/Movie.mkv"`, then test a `.m3u` playlist and a standalone `.srt` the same way. | Media file opens in the existing app and raises/activates it; document-type lists match `Info.plist`. Current known gap: playlist/subtitle opens through `OpenPaths` are expected to report unsupported/no media (not import/attach); record the exact behavior and whether a second instance appears. | Console/stderr/log excerpt with normalized paths, screenshots, Activity Monitor single-process check. |
| 5 | Dock-click/minimize/reopen the running app; with a second Finder/open launch while the primary is running. | Dock click/reopen raises or activates per GPUI `on_reopen` (empty-open inputs route `Raise`); second launch routes to the single primary rather than creating a second engine/socket owner. | Screenshot/recording, process list, log lines for forwarded/reopen requests. |
| 6 | IPC edge checks: with primary running launch a secondary with no paths and with `--hwdec videotoolbox` or `--software-render`; test `LUMINA_NO_IPC=1`; kill/exit primary and relaunch; inspect default vs `LUMINA_SOCKET` paths. | Secondary `--hwdec`/`--software-render` requests are rejected nonzero (even with no paths) rather than silently dropped; `LUMINA_NO_IPC=1` starts standalone; clean exit removes the socket; stale socket is cleaned only when no live listener; `--enqueue` preserved. | Terminal outputs/exit codes, socket `ls -l` before/after, logs. |
| 7 | Press Ctrl+U and open a direct URL, then use Resolve Playlist with yt-dlp present and again with it unavailable; try opening a custom `lumina://` URL via `open`. | Direct URL submits to playback or shows OSD error; resolver produces playlist items with titles/durations or shows yt-dlp-not-found/resolve-failed OSD; no custom URL scheme is registered in `Info.plist` (custom URL is not routed to the app). | Screenshots/OSD, yt-dlp version, `plutil -p "Lumina Player.app/Contents/Info.plist"`, logs. |
| 8 | Verify rendered document types from the built app bundle (`plutil -p ...Info.plist`) against the four extension groups and try one sample of each Video/Audio/Playlist/Subtitle via Finder. | Rendered Video/Audio/Playlist/Subtitle extensions and `Viewer`/`Alternate` roles match `Info.plist`; record per-type actual open behavior (including the known playlist/subtitle gap). | `plutil -p` output, per-type behavior notes/screenshots. |

### P1-2 — Playback controls

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Play a video and audio file; press Space, single-click the stage, and double-click the video stage. | Space and stage single-click toggle play/pause with OSD/status/time updates; double-click toggles fullscreen without toggling playback (single-click is deferred). | Screen recording/screenshots, logs, observed OSD text. |
| 2 | Use Left/Right, Shift+Left/Right, click and drag the seek bar, and hover/click preview where available. | Position moves +/-5s / +/-30s (clamped to media/range bounds), OSD shows seek feedback, seek bar/time updates and playback resumes normally. | Short recording + timestamps/OSD, log around seek. |
| 3 | Use Up/Down volume, M mute, and the HUD volume/mute controls. | Volume changes in 5% steps clamped to 0..150 with OSD; mute toggles without losing the previous volume; audible/backend behavior matches the UI. | Screen/audio observation, OSD screenshots, logs. |
| 4 | With a multi-item queue press N/P; test P on the first item and next/previous across EOF/paused states. | N/P moves to next/previous queue item with correct highlight/title/time; P on the first item restarts it; no crash or stuck loading state. | Queue screenshot before/after, logs. |
| 5 | In Settings -> Shortcuts (or config `[keybindings]`) rebind `play_pause`/`fullscreen`/seek actions, save, restart, and try an invalid/duplicate chord. | New chords work and old defaults stop firing; invalid/duplicate drafts are rejected with a clear error and do not corrupt config; restart keeps valid bindings. | Config diff, OSD screenshot, shortcut test log. |
| 6 | With tagged media, exercise Control Center/Now Playing and hardware/media keys for play/pause/toggle/next/previous/seek/skip +/-10/30s, then stop/idle/quit. | Commands map to the active playback state (no double-fire), Now Playing title/artist/album/artwork/elapsed/rate update, and stop/idle/shutdown clears Now Playing and releases handlers. | Screenshot of Control Center, Console/log excerpt, observed media-key results. |
| 7 | Exercise titlebar/HUD/context-menu transport buttons and check for any native menu bar items. | UI transport buttons match the shortcuts and state; no native macOS menu bar/`NSStatusItem` is present on `main` (expected gap). | Screenshots of HUD/titlebar/context menu, menu-bar observation. |

### P1-3 — Audio / subtitle track selection

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Open media with at least two audio tracks; open the HUD Audio menu and press A repeatedly. | Menu lists `Off` plus every reported audio track ID/label; selecting a track or cycling A changes the active audio track (audible change + OSD + Media Info active track); playback continues without crash. | HUD menu and Media Info screenshots, audio observation, logs. |
| 2 | On media with embedded subtitles, open the Subtitles menu and press V / Shift+V; test same-track primary/secondary selection and U visibility. | V cycles primary `Off -> tracks`; Shift+V cycles secondary skipping the primary track; selecting the primary clears a conflicting secondary (and vice versa); visibility toggles; OSD confirms selection. | Subtitles menu/OSD screenshots, Media Info track list, logs. |
| 3 | Provide sidecar subtitles (`movie.srt`, `movie.en.ass`, etc.); test default `[subtitles] auto_load = true`, then set it false in Settings and reopen; also use Subtitles -> Load external subtitle and drag-drop on the stage. | Sidecars auto-discover/load when enabled (libmpv `sub-auto=fuzzy`) and are not auto-loaded when disabled; dialog/drag-drop attach an external track and show it in Media Info (drag-drop with no loaded media shows the open-media-before-subtitles OSD). | Before/after subtitle menu screenshots, config snippet, logs. |
| 4 | Switch tracks while playing/paused, seek across subtitle cues, and test an unsupported/corrupt external subtitle file. | Track changes keep playback stable, cues update, and bad files fail gracefully with an OSD/log without crashing. | Screenshots/log excerpt. |
| 5 | Select non-default audio/subtitle/secondary tracks with `resume_playback = true`, pause/quit cleanly, reopen the same file, and inspect Media Info. | Resume position and selected tracks are restored after the media loads (stored in position/history entry and re-applied via `pending_track_restore`); with `resume_playback = false`, defaults apply as documented. | Media Info before/after screenshots, history DB/config note, logs. |

### P1-4 — Settings persistence

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Launch with default env, change one setting and save; inspect config/data paths. | Config is written to the `directories` macOS config location (expected `~/Library/Application Support/lumina-player/config.toml`) and DB to the data location (`library.db`), or record the actual path; `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` overrides are honored; config is atomic/owner-only (0600 on Unix) with no leftover temp files. | `ls -l`/`stat` output, copied config path/excerpt, logs. |
| 2 | Settings -> Appearance: change language (En/ZhCn/System), theme mode (Dark/Light/System), accent, HUD opacity/auto-hide, show-remaining-time; Save; test HUD time-label click for show-remaining-time; restart. | OSD reports saved, language/theme/accent/HUD apply immediately, theme follows system appearance in System mode, HUD click toggles/persists show-remaining-time, and all values survive restart. | Config diff, before/after screenshots, restart evidence. |
| 3 | Settings -> Playback/Video/Audio/Subtitles/Network: change volume, speed, default repeat, `resume_playback`, `seek_thumbnails`, subtitle auto-load/preferred languages, `hwdec` (only AutoSafe/VideoToolbox/Off offered on macOS), and a playback profile; Save; restart. | Settings save succeeds with OSD, values apply live, config TOML contains them, restart restores them; volume clamps 0..150 and speed 0.25..4.0; unsupported persisted `hwdec` (vaapi/nvdec/vulkan) normalizes to AutoSafe and remains playable. | Config `.toml` diff, OSD/screenshots, restart Media Info/Settings screenshots. |
| 4 | Test live-vs-save semantics: change volume via Up/Down, mute with M, change speed via `[`/`]`, then quit cleanly; repeat with a forced kill after changing volume/speed. | Clean shutdown writes in-memory config changes (e.g. live volume) to `config.toml`; mute and live speed changes are session-only unless saved through Settings; forced kill loses unsaved live changes. Record exact observed behavior (this is a known limitation, not a pass/fail of a missing feature). | Before/after config excerpts and process exit method logs. |
| 5 | Set a normal window size (for example 1400x900), quit cleanly, relaunch; then enter fullscreen and quit, move the window and relaunch, and test mini mode quit. | Clean non-fullscreen exit persists `window_width`/`window_height`, next launch is centered at that size clamped to 720..3840 x 440..2160; quitting from fullscreen does not write fullscreen dimensions; window position, maximized/fullscreen/mini state are not restored (documented gap). | Screenshots/window size readout, config excerpt for each case. |
| 6 | Backup `config.toml`, write invalid TOML (or make it unreadable), launch, then attempt a Settings save; also toggle `desktop_notifications`, `close_to_tray` and `library_auto_watch` in Settings. | Invalid/unreadable config falls back to defaults with a warning and does not overwrite the existing file; that session's save path is disabled/errors visibly rather than clobbering; notification/tray/watcher toggles persist in config but on macOS today trigger no permission prompt, tray-hide or watcher activity (deferred/no-op). Restore the config afterward. | Warning log, config checksum before/after, OSD screenshots. |

### P1-5 — Fullscreen

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Start playback, press F to enter fullscreen, then Esc to leave; repeat via titlebar fullscreen button, context-menu Fullscreen item, and double-click video stage/titlebar. | Each entry/exit path toggles fullscreen through `window.toggle_fullscreen()`; video/SW frames fill the display correctly, aspect ratio is preserved, HUD/titlebar overlays appear on pointer activity, and double-click does not toggle playback. | Screen recording/screenshots, renderer/Media Info overlay, logs. |
| 2 | In fullscreen, open the HUD/context menu/modal and press Esc first once then again; also enter mini mode and press F. | First Esc closes the highest-priority overlay (context menu -> open menu -> fullscreen -> modal -> mini -> sidebar -> stats); second Esc exits fullscreen; F from mini exits mini first and then enters fullscreen. | Key-sequence notes, screenshots, logs. |
| 3 | While fullscreen, resize/display changes, use a second display/Space, hide/show Dock/menu bar, play/seek/pause, and quit from fullscreen; relaunch. | Native macOS fullscreen/Space behavior and rendering are sane (record what GPUI actually does: own Space vs fill, menu bar/Dock visibility, display focus); resize handles are absent in fullscreen; quitting in fullscreen preserves the previous non-fullscreen window size on next launch rather than fullscreen dimensions. | Multi-display/Space screenshots, window-size/config evidence, logs. |
| 4 | Verify expected gaps: check for a native macOS menu bar/View menu item and confirm fullscreen state restore after restart. | No native menu bar/`NSStatusItem` exists on `main`; fullscreen state is not persisted across launches (documented gaps, not regressions). | Screenshot/menu observation and restart note. |

### P1-6 — Playlist

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Press L to open the sidebar Playlist tab; use Open File, Open Folder (with nested subfolders present), Open URL, Repeat cycle, Clear. | Playlist tab shows queue/current highlight; Open Folder adds direct supported media only (non-recursive — record if nested files are absent as expected); repeat cycles Off/Repeat All/Repeat One/Shuffle; Clear stops playback and empties the queue. | Sidebar screenshots before/after, nested-folder result note, logs. |
| 2 | Drag-drop mixed files/folders/CUE/M3U/subtitles/lyrics onto the stage; add via CLI `--enqueue` and Open URL. | Supported media/dirs/CUE/M3U import with expected entries; subtitles attach only after media is loaded (or pair in a single drop), otherwise show the open-media hint; queue contains deduplicated explicit multi-path additions. | Queue screenshots, M3U/subtitle files used, logs. |
| 3 | Click a row to play, remove the current and non-current rows, drag the grip to reorder, use up/down arrows, sort A-Z, deduplicate, and reorder while a search filter is active. | Row click plays the selected queue index; drag reorder works only with empty filter (documented gap while filtering), up/down/remove mutate the queue; removing current advances to the next item or stops/reset if none; current highlight/cursor stays consistent and playback continues. | Screen recording/queue screenshots, logs. |
| 4 | Create an `.m3u` with UTF-8 BOM, comments, `#EXTINF` title/duration, relative paths, a network URI, and `#EXTVLCOPT:start-time/stop-time`; import via sidebar Import M3U, export the current queue via Export M3U, inspect and re-import the export. | Import resolves relative paths against the playlist directory, preserves titles/durations/ranges/URIs, and reports imported count; export writes a valid M3U of the queue; re-import round-trips entries. | `.m3u` contents, queue screenshots, OSD counts. |
| 5 | Build a 3-item queue, select item 2, quit cleanly; relaunch and press Space/click the Welcome "Last session" row; inspect `library.db` if needed. | Startup restores queue + cursor without autoplay, shows "Last session: <title> — press Space to continue", and Space/click starts the restored cursor item; queue mutations/shutdown persist to SQLite `library.db`; if DB open fails, log warns and in-memory fallback is used. | Welcome screenshot, queue list after restart, `sqlite3` query or log excerpt. |
| 6 | Use Save queue as a named playlist in the Playlist tab, then in Saved tab load/rename/delete/reload it after restarting the app. | Named saved playlist and items persist in the library DB, reload/rename/delete work, loading selects/plays according to the saved entries, and state survives restart. | Saved-tab screenshots, DB/config notes, logs. |
| 7 | Check the documented P1-1 gap: open an `.m3u` via Finder/CLI and a playlist reorder with a non-empty filter. | Current behavior is recorded accurately (OpenPaths does not route M3U import; filter disables drag reorder) and any unexpected difference is reported as a defect. | Exact steps/screenshots/logs. |

### P1 acceptance evidence log (fill on a real Mac)

| Date | Build SHA | Mac model / macOS | Area (P1-1..P1-6) | Result (Pass / Fail / Blocked) | Evidence (screenshots, logs, config/DB excerpts) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| _pending (UNVERIFIED)_ | | | | | |

## macOS verification checklist

Owner box-ticking list for level (c) above and the P4 manual sign-off. **All
items below are runtime checks that remain unverified** and require owner Mac
hardware (plus owner signing credentials where noted). The detailed P1-1..P1-6
steps, expected results and evidence fields live in the
[P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified)
above and the [P1 acceptance evidence log](#p1-acceptance-evidence-log-fill-on-a-real-mac).

> **Current verification limitation:** the owner has no Mac available right
> now. macOS runtime/GPU/media-key/Apple Events/signing/Gatekeeper verification
> and throwaway Mac prototypes are deferred until a Mac is available. CI covers
> compile + headless SW tests only (`.github/workflows/cross-platform.yml`
> macOS job as extended by PR #32 / merge `6b12114`; latest recorded passing
> run at `main` `4143662`), and CI does not validate GPU/Metal/VideoToolbox
> hardware behavior or interactive P1 flows.
>
> **M2 decision:** keep SW + VideoToolbox-copy as the shipping macOS baseline.
> CGL headless OpenGL FBO + double-buffered PBO readback is the next candidate
> macOS GPU renderer but is deferred pending a real-Mac prototype; true
> zero-copy (libmpv `CVPixelBuffer` -> `gpui::surface()`) is deferred. No GPUI
> patch for v1; SDR BGRA8 first; 4K60 and HDR/10-bit and GPUI forks are out of
> v1 scope pending a later owner decision; CPU PBO readback is acceptable for
> the first macOS GPU renderer.

- **Item 60** (Compass macOS dispatch wiring, PR #30) is **merged on `main`**
  (`cdd62c3`); runtime checks below still await a Mac.
- **Item 61** (Compass UI capability filtering and the agreed fallback for
  unsupported persisted `hwdec` modes, PR #46) is **merged on `main`**
  (`0159ea1`).
- **Item 104 / PR #71** packaging and unsigned release skeleton is **merged on
  `main`** (`10bbbdb`); **Item 116** adds the P1 acceptance matrix/runbook,
  lowercase macOS bundle id and static consistency checks in this refresh.
- **Planned / deferred** marks work with no implementation on `main` yet
  (menu bar, notifications, native power actions, macOS GPU renderer,
  packaging/signing runtime); verify it only once the implementation lands.

`HwDecMode::VideoToolbox` (`videotoolbox-copy` in libmpv), the static
`PlaybackBackend::hwdec_capabilities()` query and the Item 61 UI
capability-filtering wiring are on `main`; the headless SW tests run on macOS
CI, but every interactive/hardware macOS runtime result below remains pending.

### M1 — hardware decode and renderer runtime (owner Mac; UNVERIFIED)

- [ ] Build and launch the macOS app (GUI) with Item 60 dispatch wiring on
  `main`; confirm the renderer baseline remains Software (`SW`) with correct
  video frames/playback under both `LUMINA_RENDERER=sw` and the default launch
  (no env override). Record the renderer shown in Media Info and the `I`
  diagnostics overlay. (Headless SW playback is exercised by the macOS CI job,
  but interactive GUI/launch behavior is not.)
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
  Settings -> Video selection persist and produce the same observed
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
- [ ] **[Item 61, merged PR #46]** Confirm only supported modes appear in the
  title-bar hardware-decoding menu, Settings -> Video and settings profiles on
  macOS (`AutoSafe`, `VideoToolbox`, `Off` under v1 static reporting), and that
  an unsupported persisted config mode (for example `vaapi`, `nvdec`,
  `vulkan`) takes the agreed fallback and remains playable.
- [ ] **[Deferred] CGL/GPU renderer prototype:** only after a real-Mac
  prototype of CGL headless OpenGL FBO + double-buffered PBO readback is
  approved and implemented, verify GPU rendering, resize/fullscreen,
  audio/video sync, frame lifetime/`drop_image`, and performance; do not expect
  a `renderer_macos.rs` module on `main` yet (CGL/PBO and zero-copy are
  deferred per the M2 decision).

> **v1 probe decision:** `hwdec_capabilities()` is static cfg reporting
> (`[AutoSafe, VideoToolbox, Off]` on macOS) plus `AutoSafe` libmpv fallback; a
> runtime VideoToolbox availability probe is deferred/optional unless the owner
> requests it.

### P1 — acceptance areas (owner Mac; UNVERIFIED)

Detailed steps, expected results and evidence fields are in the
[P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified);
tick an item only after completing its runbook rows on real Mac hardware and
recording the evidence in the [evidence log](#p1-acceptance-evidence-log-fill-on-a-real-mac).

- [ ] **P1-1 Open file / open URL:** CLI args (`--enqueue`, relative paths,
  URLs, folder/CUE handling), Finder/Open With/`open -a` media open, reopen/
  dock-click, single-instance IPC forwarding + launch-flag rejection,
  `LUMINA_NO_IPC=1`, socket override/cleanup, Ctrl+U URL/resolve dialog; record
  the known playlist/subtitle `OpenPaths` gap and absence of a custom URL
  scheme.
- [ ] **P1-2 Playback controls:** Space/stage click play/pause (double-click
  fullscreen isolation), seek +/-5s/+/-30s/seek bar, volume +/-5% clamp
  0..150/mute, N/P next/previous, customizable shortcuts, HUD/titlebar/
  context-menu controls, and Control Center/media-key remote commands.
- [ ] **P1-3 Audio / subtitle track selection:** Audio menu/A cycle, Subtitles
  menu/V/Shift+V primary+secondary selection with mutual exclusion, external
  sidecar auto-load/dialog/drag-drop, track persistence on resume, Media Info
  track listing.
- [ ] **P1-4 Settings persistence:** macOS config/data paths + overrides and
  atomic/0600 write, Appearance language/theme/accent/HUD persistence,
  Playback/Video/Audio/Subtitles/Network settings + hwdec capability filtering,
  clean-exit vs forced-kill live change behavior, window width/height restore
  (and documented gaps: position/maximized/fullscreen, invalid-config session
  persistence, no-op notification/tray/watcher toggles).
- [ ] **P1-5 Fullscreen:** F/Esc, titlebar/context menu/command palette/
  double-click paths, Esc overlay priority, mini-player interaction, native
  fullscreen/Spaces/multi-display rendering and restore; confirm no native
  macOS menu bar and no fullscreen-state persistence.
- [ ] **P1-6 Playlist:** sidebar Open File/Folder/URL, add/remove/reorder/
  select/play, drag-drop and file-type handling, M3U import/export round-trip,
  queue+cursor persistence via `library.db`/Welcome last-session, named saved
  playlists; record the known non-recursive folder scan, filter-disabled drag
  reorder and Finder M3U-open gaps.

### P1 — platform bridge (owner Mac; UNVERIFIED)

- [ ] **[Item 60, merged PR #30] Now Playing / media keys:** with a tagged
  local file (title, artist, album, artwork), confirm Control Center/Now
  Playing and media keys cover play, pause, toggle, next, previous, seek
  (including track-scoped position) and skip +/-10/30s, elapsed/rate updates,
  and that stop/idle/shutdown clears Now Playing and unregisters handlers
  without leaks or double-firing.
- [ ] **[Item 60, merged PR #30] Idle inhibition:** while playing a loaded
  source, confirm the `PreventUserIdleDisplaySleep` IOPMAssertion is held
  (`pmset -g assertions`); pause/stop/EOF/idle/shutdown releases it; an
  assertion failure logs and playback continues.
- [ ] **[Item 60, merged PR #30] Always-on-top:** confirm pin sets floating
  `NSWindow.level`, unpin restores normal level, fullscreen/Spaces behavior is
  sane, window recreation re-applies state (including whether
  `window_replaced` is invoked), and unavailable windows return
  `AlwaysOnTopOutcome::Unsupported` without breaking the UI.
- [ ] **[Item 60, merged PR #30] Apple Events / file open:** open associated
  media from Finder, Open With, `open -a`, and drag onto the dock icon; confirm
  paths/`file://` URLs open in the app and raise the window,
  `CFBundleDocumentTypes` extensions/roles match `lumina-core`, subtitle
  behavior is recorded, and launch flags are not forwarded. Known P1-1 gap:
  Finder/CLI `.m3u`/`.m3u8` and standalone subtitle opens currently route
  through `OpenPaths`/`open_sources` instead of M3U import/external-subtitle
  attach; record actual behavior (dialogs and drag-drop are the supported
  paths on `main`).
- [ ] **Single instance / IPC:** from a terminal, `lumina-player <file>`
  forwards to the running primary over the Unix socket (`LUMINA_SOCKET`
  override and default per-UID temp-dir socket), `--enqueue` appends, secondary
  `--hwdec`/`--software-render` are rejected, `LUMINA_NO_IPC=1` runs standalone,
  and stale-socket/graceful-exit cleanup works.
- [ ] **[Item 60, merged PR #30] Single instance / LaunchServices:** a second
  Finder/`open` launch routes the Apple Event to the existing instance rather
  than spawning an unsafe second owner; reopen/dock-click raises the window as
  agreed (GPUI `on_reopen` sends `Raise` when no visible windows exist).
- [ ] **Menu bar (`NSStatusItem`, planned; not on `main`):** once implemented
  and wired, verify Show/Hide, Play/Pause, Next, Previous, Quit, localized
  labels, template icon in light/dark menu bars, main-thread update
  marshalling, and the agreed dock-icon activation policy (regular app for the
  pilot).
- [ ] **Notifications (deferred no-op):** confirm track changes and startup
  show no notification and request no permission prompt while the no-op
  `notify_track_change` policy stands; re-check only after signed bundle
  identity and permission UX are approved.
- [ ] **Power actions (planned; current non-Linux stubs):** confirm suspend and
  lock screen return clean non-fatal errors without crashing; once native
  implementations land, verify suspend and lock screen on real hardware plus
  denial/error handling.

### Packaging, signing and Gatekeeper (owner Mac; UNVERIFIED)

- [ ] Build the `.app` on macOS with a real release binary via
  `packaging/macos/build-app.sh`; verify rendered `Info.plist` tokens (including
  the owner-approved `13.0` minimum), bundle layout, `.icns`, optional
  `Contents/Frameworks`, and Finder launch.
- [ ] Release bundling: pin the libmpv build/version, copy
  `libmpv.*.dylib` and non-system codec dylibs into `Contents/Frameworks`,
  rewrite `-id`/dependencies/rpaths with `install_name_tool`, sign nested
  dylibs first, ship LGPL/GPL notices/source information, and verify the app
  launches without Homebrew present. (Current `build-app.sh` only copies
  dylibs unchanged.)
- [ ] Helper binaries in a Finder-launched app: verify `[export] ffmpeg_path` /
  `[network] ytdl_path` overrides or the implemented PATH-independent lookup
  (`Contents/Helpers`, `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`,
  `/bin`, then `PATH`); clip export, contact sheets, embedded subtitle
  extraction, video probe and yt-dlp resolution work or show the unavailable
  hint; check the libmpv yt-dlp hook path if needed.
- [ ] Build a DMG with `packaging/macos/build-dmg.sh` on macOS: `hdiutil` UDZO
  image mounts, the `/Applications` symlink drag works, and the app launches
  from the mounted image (the draft does not sign or notarize).
- [ ] Signing/notarization/Gatekeeper (owner-held Developer ID certificate and
  notarytool keychain profile only; first release manually on a Mac):
  `packaging/macos/sign-and-notarize.sh` signs nested dylibs/helpers first,
  applies hardened runtime and entitlements, passes
  `codesign --verify --deep --strict --verbose=2`, notarytool
  submission/staple validation and `spctl --assess`; first launch of the
  downloaded/quarantined DMG on a clean Mac passes Gatekeeper; record whether
  `disable-library-validation` is still required.
- [ ] Homebrew cask/tap: only after the first signed-and-notarized DMG exists,
  publish the cask/tap once the owner chooses the tap repository and approves
  the release workflow; verify `zap` paths and cask syntax on macOS.

## Open questions

1. **Mac availability for runtime verification and prototypes:** the owner has
   no Mac right now; when will a Mac be available for the manual checklist,
   signing/Gatekeeper verification and the deferred CGL headless FBO +
   double-buffered PBO prototype?
2. **Subtitle/playlist `CFBundleDocumentTypes`:** whether the subtitle and
   playlist groups should stay `Alternate`/`Viewer` or be adjusted after real
   LaunchServices testing; confirm subtitle open-as-media behavior.
3. **LaunchServices / reopen behavior:** whether `LSMultipleInstancesProhibited`
   should be set, whether dock-click/reopen should emit `Raise` vs
   `ToggleWindow`, and whether closing the last window keeps the app alive
   (relevant to a future menu bar).
4. **Entitlements:** whether to keep `com.apple.security.cs.disable-library-validation`
   after all bundled dylibs are signed with the same Team ID; App Sandbox is
   assumed permanently out of scope for a player that opens arbitrary paths and
   spawns helpers.
5. **HDR / 4K60 later decision:** v1 is SDR BGRA8 with SW + VideoToolbox-copy;
   whether/when to pursue 4K60, HDR/10-bit or a GPUI fork remains a later owner
   decision (CGL/PBO GPU renderer prototype deferred pending Mac).
6. **Notifications:** when to implement `UNUserNotificationCenter` after signed
   bundle identity and permission prompt UX are approved (currently deferred
   no-op).
7. **Homebrew cask/tap ownership:** tap repository name/ownership (for example
   `ethanffu/tap`) and who updates casks on release; publishing waits until
   after the first signed-and-notarized DMG, and cask/tap publication (including
   any workflow automation) needs separate owner approval.
8. **Release libmpv pin:** which exact pinned libmpv build and non-system
   codec dylib set to redistribute in `Contents/Frameworks` (and how to handle
   LGPL/GPL notices/source information) still needs selection/verification.
9. **Menu bar / power-action UX:** activation policy for a future menu bar
   (regular app for the pilot, accessory later only with owner UX approval) and
   native suspend/lock-screen API choices (`IOPMSleepSystem` vs alternative;
   `SACLockScreenImmediate` vs alternative) after real-Mac investigation.
10. **Bundle identifier (resolved 2026-12-18, Helm/owner decision):** macOS
    uses lowercase `io.github.ethanffu.luminaplayer` for `CFBundleIdentifier`,
    cask zap paths, `build-app.sh`/`validate-static.sh` and `docs/MACOS.md`;
    the same lowercase identifier applies to iOS/iPadOS, Android and OHOS. The
    Linux desktop app id `io.github.ethanffu.LuminaPlayer` stays unchanged for
    packaging compatibility (Linux assets, `.desktop`/metainfo, AppImage/Arch
    scripts, MPRIS/Niri/tray ids and shared READMEs remain mixed-case). The
    shared runtime `app_id` literal in `crates/lumina-app/src/main.rs` is out of
    Tiller scope; if the owner later wants runtime `app_id` harmonized, Compass
    should update it in a shared change (not required for the macOS bundle id).

## Proposed next slices

- **P0 — compile baseline and CI (done on `main`; keep green):** the
  cross-platform workflow (PR #14) and its macOS job extension with Homebrew
  `mpv`/`ffmpeg` + headless SW tests (PR #32, `6b12114`) are merged; the
  `4143662` `main` run passed the workspace compile check and headless SW test
  step. Owner-approved defaults are min macOS `13.0` and arm64-first pilot.
  Remaining: keep macOS CI green (watch the headless suite for platform
  flakiness), optionally add `lumina-app` tests and `build-app.sh`/
  `build-dmg.sh` smoke runs with Helm/Compass approval, and verify the `13.0`
  deployment target on a real Mac.
- **P1 — platform bridge and acceptance:** pure modules (PR #20), native
  adapters (PR #27), dispatch wiring (PR #30), GPUI open/reopen hooks, and the
  Item 116 P1 acceptance matrix/manual runbook + static checks (this refresh);
  Now Playing/media keys, idle inhibition, always-on-top,
  Apple Event open/reopen + Unix socket IPC, and the six P1 runtime areas
  (open/URL, playback controls, track selection, settings persistence,
  fullscreen, playlist) are implemented but runtime-unverified. Remaining:
  manual Mac execution of the P1 runbook/evidence log and bridge checklist;
  implement menu bar `NSStatusItem` (planned; deps already declared; Tiller
  module + Compass/app wiring); optionally route `.m3u`/subtitle document opens
  through shared request-sharing wiring; keep notifications deferred no-op and
  power actions as non-Linux stubs until approved/implemented.
- **P2 — renderer and hardware decode:** `HwDecMode::VideoToolbox`, static
  capability reporting (PR #23) and UI/controller/config/snapshot capability
  filtering (PR #46) are merged; SW + VideoToolbox-copy is the shipping
  baseline. Remaining: verify the SW + `auto-safe`/`videotoolbox-copy` baseline
  on real Mac hardware; prototype CGL headless OpenGL FBO + double-buffered PBO
  readback only when a Mac is available and the owner approves moving beyond
  the deferred state; keep true zero-copy, 4K60, HDR/10-bit and GPUI forks out
  of v1; no `renderer_macos.rs` exists yet.
- **P3 — bundle, sign and release:** packaging skeleton and unsigned
  `release-macos.yml` skeleton (Item 104/PR #71) exist; owner-approved defaults
  are min macOS `13.0`, arm64-first, pinned libmpv + non-system codec dylibs in
  `Contents/Frameworks` with rpath/install-name rewrite, signing and LGPL/GPL
  notices, Homebrew `mpv` for dev/CI only, no bundled helpers yet, owner-held
  Developer ID/notarytool custody, first release manual on Mac, and cask/tap
  only after the first signed-notarized DMG. Remaining: dispatch the unsigned
  workflow on a macOS runner to verify app/DMG artifact steps; pin the libmpv
  build/version, implement macOS-only rpath/install-name packaging and icon
  generation, verify `build-app.sh`/`build-dmg.sh` on macOS; owner provisions
  credentials and runs `sign-and-notarize.sh` against Apple/Gatekeeper on a
  clean Mac; then separately approve signing/notarization workflow stages,
  tag/release publication and cask/tap publication.
- **P4 — UX polish and verification:** menu bar template icons/activation
  policy, file association and LaunchServices polish (including playlist/
  subtitle open routing), Now Playing artwork/media-key polish, notification
  and power-action UX, macOS-specific window chrome/fullscreen/Spaces behavior,
  and owner manual P1 runbook/checklist sign-off once a Mac is available
  ([P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified) and
  [macOS verification checklist](#macos-verification-checklist)).

## References

- `crates/lumina-platform/src/lib.rs` — `PlatformBridge` (including macOS
  fields/start/update/shutdown and always-on-top wrapper), `PlatformCommand`,
  `PlatformError`, Linux-only module gates and remaining non-Linux stubs.
- `crates/lumina-platform/src/macos/` — pure decision modules
  (`now_playing.rs`, `idle_inhibit.rs`, `always_on_top.rs`, `open_file.rs`),
  native adapters (`*_native.rs`) and `README.md`.
- `crates/lumina-platform/src/ipc.rs` — shared `IpcRequest`, Unix socket
  transport and non-Unix stubs.
- `crates/lumina-platform/src/power.rs` — `PowerAction` and non-Linux/Windows
  error stubs.
- `crates/lumina-platform/src/dialog.rs` — `rfd` dialogs and extension-based
  filters.
- `crates/lumina-core/src/playlist.rs` — extension constants.
- `crates/lumina-core/src/backend.rs`, `config.rs`, `state/snapshot.rs`,
  `state/controller.rs` — `PlaybackBackend`, `HwDecMode`,
  `HwDecCapabilities::hwdec_capabilities`, UI/controller capability filtering
  and persisted-mode normalization.
- `crates/lumina-core/src/process.rs`, `export.rs`, `stream.rs` —
  PATH-independent macOS helper lookup, `ffmpeg_path`/`ytdl_path` overrides.
- `crates/lumina-backend-mpv/src/lib.rs`, `src/engine/mod.rs` — renderer
  gating, software fallback and `platform_hwdec_capabilities()`; no
  `renderer_macos.rs` on `main`.
- `crates/lumina-app/src/main.rs`, `Cargo.toml`,
  `crates/lumina-app/src/macos.rs` — startup wiring, IPC and GPUI
  open/reopen hooks.
- `.github/workflows/cross-platform.yml` — Windows compile check, macOS
  compile + headless SW tests, Windows platform tests.
- `.github/workflows/release-macos.yml` — manually dispatched unsigned macOS
  packaging skeleton (SHA-pinned actions; no secrets/signing/release publication).
- `docs/ARCHITECTURE.md`, `docs/OWNERSHIP.md`, `docs/TESTING.md`,
  `docs/PACKAGING.md`.
- `packaging/macos/README.md`, `packaging/macos/Info.plist`,
  `packaging/macos/entitlements.plist`, `packaging/macos/render-homebrew-cask.sh`,
  `packaging/macos/validate-static.sh`,
  `packaging/macos/homebrew/lumina-player.rb.template`,
  `assets/macos/README.md`.
