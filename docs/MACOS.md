# macOS platform plan

Status: current macOS status/verification refresh (2026-12-18, `main`
`287dd03`; packaging/release skeleton refreshed in Item 104 on the same date.
Verify with `git fetch origin && git log --oneline -1 origin/main` in case
`main` has advanced since this refresh).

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

Implemented on `main` today: Now Playing and media keys, idle inhibition,
always-on-top, Finder/GPUI open-URL/reopen routing, Unix socket IPC, the
VideoToolbox hwdec contract and UI capability filtering, and the macOS CI
compile + headless SW test jobs. Still not implemented or deferred: menu bar
`NSStatusItem`, macOS notifications, native suspend/lock-screen actions, a
macOS GPU renderer (SW + VideoToolbox-copy is the shipping baseline), and any
signed/notarized release artifact or release workflow. Interactive macOS
runtime behavior (GUI/GPU/Metal, VideoToolbox hardware decode, media keys,
Apple Events/LaunchServices, signing/Gatekeeper) remains **unverified** because
the owner has no Mac available; macOS CI verifies compilation and headless SW
tests only and does not validate GPU/Metal/VideoToolbox hardware behavior.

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

## Current state (2026-12-18, main 16b31c2)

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
  At `16b31c2` the latest `main` workflow run passed all three jobs, including
  the macOS compile check and headless SW test step. CI does **not** run
  `lumina-app` tests or packaging/DMG/bundle smoke on macOS, and it does not
  validate GPU/Metal/VideoToolbox hardware behavior, GUI or Apple Event
  runtime behavior. (The earlier `e9a98bd` macOS run failed one headless SW
  test, `software_rotation_applies_after_crop_in_source_coordinates`; watch
  for flakiness in the new macOS headless suite.)
- **Packaging files and unsigned release skeleton** (`packaging/macos/**`,
  `assets/macos/**`, `.github/workflows/release-macos.yml`) are Tiller-owned.
  The Item 104 refresh adds `validate-static.sh`, `render-homebrew-cask.sh`,
  `build-app.sh --arch` (macOS `lipo` architecture check) and `plutil -lint` on
  the rendered plist, aligns stale placeholder wording, and adds the manually
  dispatched (`workflow_dispatch`) unsigned `.github/workflows/release-macos.yml`
  skeleton with SHA-pinned actions. The workflow validates packaging metadata,
  builds an unsigned `.app` + DMG (linking Homebrew `mpv` on the runner) and
  uploads `lumina-player-macos-unsigned` artifacts; it has no
  signing/notarization steps, secrets, tag trigger, GitHub Release creation or
  cask/tap publication (deferred stages are commented). The workflow has not
  been dispatched yet, so macOS runner packaging/DMG execution remains
  UNVERIFIED. `build-app.sh --frameworks-dir` still only copies top-level
  dylibs unchanged and does not rewrite install names/rpaths or sign; no signing
  secrets are present.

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
  headless SW tests; the compile check and that test step pass on `main` at
  `16b31c2`. For development/CI, Homebrew mpv is the approved convenience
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

- Bundle identifier `io.github.ethanffu.LuminaPlayer`, executable
  `lumina-player`, name/display name `Lumina Player`, package type `APPL`,
  icon file `LuminaPlayer`, principal class `NSApplication`,
  `NSHighResolutionCapable` true, category `public.app-category.video`,
  Apache-2.0 copyright string.
- Minimum OS `13.0` is the owner-approved default. Verify it against
  GPUI/Metal and the libmpv/FFmpeg deployment targets on CI/real hardware and
  raise to `14.0` only if required; changing it is a one-line token/argument
  change. The stale "placeholder" wording in `Info.plist` and the packaging
  README has been aligned with the approved default; verifying the deployment
  target against GPUI/libmpv still awaits a real Mac. Bundle identifier
  `io.github.ethanffu.LuminaPlayer` matches the current README/Linux app id;
  `docs/OWNERSHIP.md` records the lowercase root decision
  `io.github.ethanffu.luminaplayer`, so identifier harmonization remains an
  owner/Helm question because shared docs/Linux assets would also change.
- `CFBundleDocumentTypes` declares separate Video, Audio, Playlist and
  Subtitle groups with `CFBundleTypeRole = Viewer` and
  `LSHandlerRank = Alternate` (the player should not forcibly steal the
  system default handler from QuickTime/mpv). Extensions mirror
  `crates/lumina-core/src/playlist.rs` exactly; Video/Audio also declare
  `LSItemContentTypes` `public.movie`/`public.audio`. The subtitle group is
  included because core discovers external subtitles, though its runtime
  open-as-media behavior still needs testing; revisit roles/ranks after real
  LaunchServices testing.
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
| (a) Linux static/parse checks | `packaging/macos/validate-static.sh`: `bash -n` on scripts; plists parsed via `python3`/`plistlib` with key/type assertions (and `plutil -lint` on macOS); document-type extensions checked against `crates/lumina-core/src/playlist.rs`; cask template render/SHA checks; `release-macos.yml` action full-SHA/no-secrets/reference checks and YAML parse when PyYAML available; `build-app.sh` dummy assembly with rendered Info.plist assertions; pure-Rust macOS decision-module unit tests (`cargo test -p lumina-platform --locked`) via `#[cfg(any(target_os = "macos", test))]` | `packaging/macos/validate-static.sh` (documented in `packaging/macos/README.md`); release workflow also calls it; pure module tests run on Linux/Windows | **Verified on Linux** for the packaging skeleton, unsigned workflow static checks (Item 104) and pure macOS modules (see PR #17/#20/#23 validation evidence); Ruby is absent locally so rendered cask Ruby syntax is unverified; `shellcheck`/`plutil`/`lipo`/`hdiutil` are unavailable on Linux |
| (b) GitHub macOS CI compile/unit/headless-SW | `cargo check/test` on macOS runner, including headless software-renderer playback tests for `lumina-platform` and `lumina-backend-mpv`; `.github/workflows/release-macos.yml` is a manual `workflow_dispatch` unsigned packaging skeleton (not yet dispatched); no `lumina-app` tests or shared-workflow packaging smoke | `.github/workflows/cross-platform.yml` macOS job on `macos-15` (PR #14, extended by PR #32 `6b12114`): `cargo check --workspace --all-targets --locked`; Homebrew `mpv`/`ffmpeg`; `LUMINA_RENDERER=sw` + `LIBRARY_PATH`/`DYLD_FALLBACK_LIBRARY_PATH=$HOMEBREW_PREFIX/lib` running `cargo test -p lumina-platform --locked` and `cargo test -p lumina-backend-mpv --locked`. `.github/workflows/release-macos.yml` (Item 104) statically validates packaging metadata then builds/uploads unsigned `.app` zip + DMG artifacts on `macos-15`; no secrets/signing/release publication | **Verified on macOS CI** (recorded at `main` `16b31c2`): the workspace compile check and headless SW test step passed; re-check the current head run. `lumina-app` tests, `build-app.sh`/`build-dmg.sh` smoke on macOS and GPU/Metal/VideoToolbox hardware behavior remain unverified on CI (`build-dmg.sh`/`sign-and-notarize.sh` were only syntax/help/refusal-checked on Linux). The unsigned `release-macos.yml` skeleton has not been dispatched on a macOS runner, so its packaging/DMG/artifact steps are unverified. The earlier `e9a98bd` run failed one headless rotation test; watch for flakiness. |
| (c) Owner manual checklist on real Mac | GUI launch, SW rendering, menu bar Show/Hide/play/next/prev/quit (planned), Now Playing and media keys, idle inhibition, always-on-top, Apple Event file open/single instance/LaunchServices, CLI IPC forwarding, notifications decision, power actions, VideoToolbox decode, deferred CGL/PBO or zero-copy GPU rendering, and Gatekeeper launch of the notarized DMG | Owner hardware checklist (see [macOS verification checklist](#macos-verification-checklist) below) | **Unverified/deferred**: owner has no Mac hardware and signing credentials are held by the owner; all runtime checks await a Mac |

Explicitly unverified items: interactive macOS GUI/GPUI window creation and
client titlebar behavior; `rfd` dialogs on macOS; VideoToolbox hardware decode
and `hwdec-current` values; Metal/CGL/PBO GPU rendering (deferred) and
GPU/color/HDR behavior; menu bar `NSStatusItem` (not implemented);
`UNUserNotificationCenter` notifications (deferred no-op); native suspend and
lock-screen actions (stubs); Apple Event/LaunchServices routing and reopen/
single-instance behavior in a real app bundle; helper discovery in a
Finder-launched app; `hdiutil` DMG generation; `.icns`/menu bar asset
generation; cask Ruby syntax; code signing, notarization, stapling and
Gatekeeper assessment; distribution libmpv/codec dylib rpath rewriting and
linking.

## macOS verification checklist

Owner box-ticking list for level (c) above and the P4 manual sign-off. **All
items below are runtime checks that remain unverified** and require owner Mac
hardware (plus owner signing credentials where noted).

> **Current verification limitation:** the owner has no Mac available right
> now. macOS runtime/GPU/media-key/Apple Events/signing/Gatekeeper verification
> and throwaway Mac prototypes are deferred until a Mac is available. CI covers
> compile + headless SW tests only (`.github/workflows/cross-platform.yml`
> macOS job as extended by PR #32 / merge `6b12114`), and CI does not validate
> GPU/Metal/VideoToolbox hardware behavior.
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
  behavior is recorded, and launch flags are not forwarded.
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
10. **Bundle identifier harmonization:** `docs/OWNERSHIP.md` records the owner
    root decision `io.github.ethanffu.luminaplayer` for desktop packaging
    conventions, while current README/Linux assets/macOS `Info.plist`/cask use
    `io.github.ethanffu.LuminaPlayer`. Confirm whether to keep the mixed-case id
    for macOS/Linux or migrate shared docs/assets (Helm/Compass-owned) too.

## Proposed next slices

- **P0 — compile baseline and CI (done on `main`; keep green):** the
  cross-platform workflow (PR #14) and its macOS job extension with Homebrew
  `mpv`/`ffmpeg` + headless SW tests (PR #32, `6b12114`) are merged; the
  `16b31c2` `main` run passed the workspace compile check and headless SW test
  step. Owner-approved defaults are min macOS `13.0` and arm64-first pilot.
  Remaining: keep macOS CI green (watch the headless suite for platform
  flakiness), optionally add `lumina-app` tests and `build-app.sh`/
  `build-dmg.sh` smoke runs with Helm/Compass approval, and verify the `13.0`
  deployment target on a real Mac.
- **P1 — platform bridge:** pure modules (PR #20), native adapters (PR #27),
  dispatch wiring (PR #30) and GPUI open/reopen hooks are merged; Now Playing/
  media keys, idle inhibition, always-on-top and Apple Event open/reopen +
  Unix socket IPC are implemented but runtime-unverified. Remaining: manual Mac
  verification of all P1 checklist items; implement menu bar `NSStatusItem`
  (planned; deps already declared; Tiller module + Compass/app wiring); keep
  notifications deferred no-op and power actions as non-Linux stubs until
  approved/implemented.
- **P2 — renderer and hardware decode:** `HwDecMode::VideoToolbox`, static
  capability reporting (PR #23) and UI/controller/config/snapshot capability
  filtering (PR #46) are merged; SW + VideoToolbox-copy is the shipping
  baseline. Remaining: verify the SW + `auto-safe`/`videotoolbox-copy` baseline
  on real Mac hardware; prototype CGL headless OpenGL FBO + double-buffered PBO
  readback only when a Mac is available and the owner approves moving beyond
  the deferred state; keep true zero-copy, 4K60, HDR/10-bit and GPUI forks out
  of v1; no `renderer_macos.rs` exists yet.
- **P3 — bundle, sign and release:** packaging skeleton and unsigned
  `release-macos.yml` skeleton (Item 104) exist; owner-approved defaults are
  min macOS `13.0`, arm64-first, pinned libmpv + non-system codec dylibs in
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
  policy, file association and LaunchServices polish, Now Playing artwork/
  media-key polish, notification and power-action UX, macOS-specific window
  chrome/fullscreen/Spaces behavior, and owner manual checklist sign-off once
  a Mac is available ([macOS verification checklist](#macos-verification-checklist)).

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
