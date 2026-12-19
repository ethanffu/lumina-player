# macOS platform plan

Status: current macOS status/verification refresh (2026-12-19, `main`
`8d85e37`; PR #71 packaging/release skeleton, Item 116 P1 acceptance
matrix/runbook and lowercase macOS bundle identifier, Item 127 P2 acceptance
matrix/runbook, PR #126 menu bar/notification/native-power wiring, PR #139
`renderer_macos.rs` engine wiring and PR #141 headless smoke acceptance are
merged). This audit follow-up adds best-effort local notification artwork
(`NSUserNotification.contentImage` via bounded `NSImage` decode; metadata-only
fallback), honest runtime renderer capability reporting (layer attached / EDR
downgraded / fatal state), a conservative P3 acceptance matrix/runbook and
code-reference/baseline refreshes in Tiller-owned files. Item 37 added the
Tiller-owned macOS VideoToolbox-copy + IOSurface/Metal EDR renderer module
(`crates/lumina-backend-mpv/src/renderer_macos.rs`) and its host-runnable pure
policy (`crates/lumina-platform/src/macos/render_policy.rs`); the shared
`lumina-backend-mpv` wiring landed via Chord in PR #139, so the module compiles
on macOS CI, while all real-Mac HDR/EDR/VideoToolbox runtime behavior stays
**UNVERIFIED**. Verify with
`git fetch origin && git log --oneline -1 origin/main` in case `main` has
advanced since this refresh. All real-Mac runtime/device results remain
**UNVERIFIED**.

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
- `main` baseline for this refresh: `8d85e37` (PR #152 merge). All main
  workflows on `8d85e37` were green at audit time: `CI` run 50480398042,
  `Cross-platform compile` run 50480398033 (Windows compile/tests, macOS
  compile check + headless SW tests, iOS simulator) and `OHOS` run 50480398134,
  plus `Quality gates` run 50480398047. Later merged macOS work includes
  PRs #121 (menu bar/notifications/power), #126 (shared wiring), #130/#139
  (renderer engine wiring), #141 (headless smoke accepts `RendererKind::Metal`)
  and #152 (ownership/CI fix); these are compile/headless CI facts only, never
  Mac runtime verification.

Implemented on `main` today: Now Playing and media keys, idle inhibition,
always-on-top, Finder/GPUI open-URL/reopen routing, Unix socket IPC, the
VideoToolbox hwdec contract and UI capability filtering, the macOS CI compile +
headless SW test jobs, the unsigned packaging/DMG/cask skeleton and the P1
acceptance matrix/manual runbook with bundle-id/documentation consistency
checks. The Item 127 P2 audit also records the implemented shared subtitle,
library, history/playlist, theme/i18n and Mini Player flows plus the
macOS-owned Now Playing/media-key session and static P2 markers (see the P2
matrix/runbook below; runtime remains unverified). Item 17 added menu bar
`NSStatusItem`, macOS track-change notifications and native
suspend/lock-screen/shutdown actions in Tiller-owned modules; PR #126 wired
the shared `PlatformBridge`/`power.rs` arms (runtime remains **UNVERIFIED** on
Mac hardware). Item 37 added the macOS GPU/HDR renderer implementation
(`crates/lumina-backend-mpv/src/renderer_macos.rs`) and its pure policy/tests
(`crates/lumina-platform/src/macos/render_policy.rs`); Chord's shared
`lumina-backend-mpv` wiring landed in PR #139 (module declaration,
macOS-target dependency and `engine/mod.rs` dispatch), so cargo/macOS CI now
compile `renderer_macos.rs`, while real-Mac GPU/EDR/VideoToolbox runtime
remains **UNVERIFIED**. Still absent/unchanged: any signed/notarized release
artifact or release-enabled workflow (only the manually dispatched unsigned
skeleton exists). Interactive
macOS runtime behavior (GUI/GPU/Metal, VideoToolbox hardware decode, P1/P2
manual flows including media keys, Apple Events/LaunchServices,
playback/track/fullscreen/settings/playlist/subtitle/library/theme/i18n/Mini
Player flows, signing/Gatekeeper) remains **unverified** because the owner has
no Mac available; macOS CI verifies compilation and headless SW tests only and
does not validate GUI/GPU/Metal/VideoToolbox hardware behavior.

Related paths:

- `crates/lumina-platform/src/macos/**` — pure Rust decision modules
  (`now_playing.rs`, `idle_inhibit.rs`, `always_on_top.rs`, `open_file.rs`,
  `menu_bar.rs`, `notifications.rs`, `power.rs`,
  `render_policy.rs`) and macOS-only native adapters
  (`now_playing_native.rs`, `idle_inhibit_native.rs`,
  `always_on_top_native.rs`, `menu_bar_native.rs`,
  `notifications_native.rs`, `power_native.rs`), plus the module README.
- `crates/lumina-backend-mpv/src/renderer_macos.rs` — Tiller-owned macOS
  VideoToolbox-copy + IOSurface/Metal EDR renderer implementation (Item 37;
  wired into the shared engine dispatch in PR #139 and compiled by macOS CI;
  real-Mac GPU/EDR/VideoToolbox runtime UNVERIFIED).
- `crates/lumina-app/src/macos.rs` — GPUI `on_open_urls`/`on_reopen` startup
  hook plus menu bar `NSStatusItem` creation and notification-click sender
  registration.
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
- `docs/OWNERSHIP.md` — Tiller-owned macOS paths and shared paths owned by Compass/Prism/Chord/Beacon.
- `docs/ARCHITECTURE.md` — cross-platform roadmap and frame/ownership invariants.

## Current state (2026-12-19, main 8d85e37; macOS parity audit follow-up)

- **P2 acceptance status (Item 127 + audit follow-up).** The six P2 areas
  audited against `main` `d7af6df` and refreshed against `8d85e37` are
  implemented primarily in shared cross-platform code
  (`lumina-core`/`lumina-ui`/`lumina-backend-mpv`) plus the macOS-owned Now
  Playing/media-key adapters in `crates/lumina-platform/src/macos/**` and the
  macOS Mini Player always-on-top delegation. The P2 acceptance matrix and
  manual runbook below list concrete code references, automated/static
  coverage and known gaps for subtitles, library, history/playlists,
  theme/i18n, Mini Player and Now Playing/media keys. All P2 runtime results
  remain **UNVERIFIED** on real Mac hardware. Known code-level gaps from the
  audit: `Language::System` only reads POSIX locale env vars (no macOS
  `AppleLanguages`/`AppleLocale` probe), `library_auto_watch` is a no-op on
  macOS (Compass façade/Cargo wiring needed), `close_to_tray` is a no-op
  because shared `PlatformBridge::tray_watcher_active()` returns `false` for
  macOS despite the implemented `NSStatusItem` (and shared UI hide-to-tray
  falls through to minimize), the subtitle font probe has no macOS CoreText
  path (Chord-owned `engine/mod.rs`), and Mini Player
  pin/fullscreen/restore/Control Center/media-key behavior remains unverified.
  Notification artwork is now best-effort attached on the legacy
  `NSUserNotification.contentImage` path (local decode failures deliver
  metadata only; runtime rendering remains UNVERIFIED).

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
- **P2 gap modules (Item 17; landed and wired in PR #126; runtime UNVERIFIED).**
  `menu_bar.rs`/`menu_bar_native.rs` implement the `NSStatusItem` model and
  adapter and `crates/lumina-app/src/macos.rs::install` creates the status item
  at startup; `notifications.rs`/`notifications_native.rs` implement lazy
  track-change notifications through the legacy `NSUserNotificationCenter` API
  and register the click-to-Raise sender at startup; `power.rs`/
  `power_native.rs` implement native suspend (IOKit `IOPMSleepSystem` with
  AppleScript sleep fallback), lock screen (`login.framework`
  `SACLockScreenImmediate`) and shutdown (AppleScript `System Events`). The
  shared `PlatformBridge::update`/`notify_track_change`/`shutdown` macOS arms
  and `crates/lumina-platform/src/power.rs` delegation landed in PR #126
  (Compass-owned shared platform files); runtime/device behavior remains
  **UNVERIFIED**. `watch_library_folders` is still a no-op and
  `tray_watcher_active` returns `false` on macOS (the shared `watcher`/`tray`
  modules are Linux-only). The menu bar `NSStatusItem` itself is implemented,
  but because `tray_watcher_active()` is `false`, `close_to_tray` still exits
  instead of hiding and shared `hide_to_tray` falls through to window
  minimize; this needs Compass façade wiring (and optionally Prism hide/restore
  semantics) rather than a Tiller-only change. Notifications now attach decoded
  local artwork best-effort via legacy `contentImage`
  (`ARTWORK_PATH_SUPPORTED = true`) with metadata-only fallback when
  decode/size checks fail, but real menu bar appearance, notification
  permission/delivery/artwork rendering, power-assertion/power-action behavior
  and AppleScript consent remain **UNVERIFIED** without macOS runtime access.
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
- **Renderer baseline is wired on `main`; real-Mac GPU/Metal/EDR runtime
  remains UNVERIFIED.**
  `crates/lumina-backend-mpv/src/lib.rs` gates `renderer_egl` to Linux desktop
  (`cfg(all(target_os = "linux", not(target_env = "ohos")))`). Item 37 added
  the Tiller-owned `crates/lumina-backend-mpv/src/renderer_macos.rs` and pure
  `crates/lumina-platform/src/macos/render_policy.rs`; Chord's shared engine
  wiring landed in PR #139 (`pub mod renderer_macos;`, macOS-target
  `lumina-platform` dependency, `RendererKind::Metal`/`Renderer::Metal` and the
  `create_renderer` arm), so cargo/macOS CI compile `renderer_macos.rs`.
  macOS selects `MacRenderer` by default and falls back to `SwRenderer`
  (`MPV_RENDER_API_TYPE_SW`) when `LUMINA_RENDERER=sw`/`force_software_renderer`
  is set or setup fails. The Linux desktop path keeps EGL/OpenGL FBO + PBO
  readback with `LUMINA_RENDERER=sw` forcing the software fallback.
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
  and `raw-window-handle` dependencies (PR #23). `lumina-backend-mpv` declares
  a macOS-target workspace dependency on `lumina-platform` for
  `renderer_macos.rs`/`render_policy.rs` (PR #139; no new external crate or
  lockfile package).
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
  At `main` `8d85e37` the `Cross-platform compile` run 50480398033 passed all
  jobs, including the macOS compile check and `Cargo test headless (macOS)`
  step; `CI` run 50480398042, `OHOS` run 50480398134 and `Quality gates` run
  50480398047 also passed. Earlier recorded green runs include `61864be` and
  PR #141's headless smoke update accepting `RendererKind::Metal`. CI does
  **not** run `lumina-app` tests or packaging/DMG/bundle smoke on macOS, and it
  does not validate GPU/Metal/VideoToolbox hardware behavior, GUI or Apple
  Event runtime behavior. (The earlier `e9a98bd` macOS run failed one headless
  SW test, `software_rotation_applies_after_crop_in_source_coordinates`; watch
  for flakiness in the macOS headless suite.)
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

### Menu bar (`NSStatusItem`) — implemented in Tiller modules; runtime unverified

- `menu_bar.rs` is the pure, host-runnable model: `MenuBarState` mirrors the
  shared `TrayUpdate`/`TrayLabels` contract (window visibility, playing flag,
  tooltip title/description, localized labels); `build_menu_entries` emits the
  ordered Show/Hide, Play/Pause, Next, Previous, separator and Quit items;
  `MenuBarAction::menu_id` / `action_for_menu_id` round-trip the `NSMenuItem`
  tags; `MenuCommand` maps to the shared
  `PlatformCommand::{ToggleWindow, TogglePlayPause, Next, Previous, Quit}`;
  `status_image_symbol` chooses the template SF Symbol (`play.circle.fill`
  while playing, `music.note` otherwise). Pure unit tests cover labels,
  tooltips, ordering, tag mapping and symbols (`cargo test -p lumina-platform
  --locked` on Windows/Linux/macOS hosts).
- `menu_bar_native.rs` (macOS-only, backed by the already-declared
  `objc2-app-kit` `NSStatusBar`/`NSStatusBarButton`/`NSStatusItem`/`NSMenu`/
  `NSMenuItem`/`NSImage` features; no new dependency) creates the status item
  with `NSStatusBar::systemStatusBar().statusItemWithLength(
  NSVariableStatusItemLength)` on the main thread after ensuring
  `NSApplication::sharedApplication`, applies the current `MenuBarState` as an
  `NSMenu` with automatic item enabling disabled whose items target a retained
  `define_class!` action object (`LuminaMenuBarActionTarget`) and selector,
  updates the button template image/tooltip, and removes the item on
  `shutdown()`. Off-main-thread updates store the desired state and apply it on
  the next main-thread call. The regular activation policy stays unchanged
  (GPUI sets `NSApplicationActivationPolicyRegular`; Dock icon remains; owner
  UX approval is still required for accessory mode).
- Wiring: `crates/lumina-app/src/macos.rs::install` calls
  `lumina_platform::macos::menu_bar_native::install(sender.clone())` after GPUI
  creates `NSApplication`. The shared `PlatformBridge::update` macOS arm now
  calls `menu_bar_native::update_from_shared` and `shutdown` calls
  `menu_bar_native::shutdown` (landed via Compass-owned shared platform files
  in PR #126), so live labels/state are wired; runtime behavior remains
  **UNVERIFIED** until checked on a Mac.
- Configuration: no new config keys. Dynamic labels use
  `i18n::tray_labels(locale)` through `TrayLabels`; the status item uses a
  system SF Symbol template image with `NSImageNameStatusAvailable` fallback
  (no reviewed custom asset yet; `assets/macos/README.md` remains the
  reference).
- **UNVERIFIED (real macOS runtime):** status item appearance in the menu bar,
  light/dark template rendering, SF Symbol availability/fallback, tooltip
  rendering, menu item activation/selector delivery to `PlatformCommand`,
  main-thread update behavior from GPUI's loop, Show/Hide window behavior, and
  status item removal on quit all need manual Mac verification. Host tests and
  macOS CI compile/unit tests do not launch AppKit UI.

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
- P1-1 audit note refreshed for current `main` (`8d85e37`; supersedes the Item
  116 note): `crates/lumina-ui/src/player/pump.rs` now classifies
  `PlatformCommand::OpenPaths` inputs in `route_open_paths` and routes
  `.m3u`/`.m3u8` files to `import_m3u_file` (first playlist open behaves like
  open, later/enqueued playlists append), standalone subtitles to
  `add_external_subtitle` when media is active (otherwise the
  open-media-before-subtitles OSD hint), and danmaku/lyrics to their loaders;
  mixed media+subtitle opens defer subtitle attachment until the media loads.
  Unit tests live in `pump.rs` (`open_paths_routes_m3u_playlists...`,
  `open_paths_attaches_standalone_subtitles...`,
  `open_paths_mixed_media_and_subtitle...`). LaunchServices/Finder runtime
  behavior in a real app bundle still needs manual verification.

### Notifications — implemented in Tiller modules; runtime unverified

- `notifications.rs` is the pure, host-runnable payload/state layer:
  `TrackNotification` mirrors the Linux/Windows payload fields (`app_name`,
  `summary`, `body`, `icon`, `timeout_ms`, `image_path`) via
  `format_track_notification`/`format_track_notification_with_fallback`
  (`Now playing`/localized fallback, `Artist · Album` body);
  `NotificationState::decide_setup` gates on feature flag, bundle identifier
  (`NSBundle.mainBundle.bundleIdentifier`) and main thread, requiring
  `InstallDelegate` once then `Ready`; `NotificationState::decide` emits
  `Present { replace_previous }`/`SkipDuplicate`/`Disabled(reason)` and
  `shutdown()` is terminal; `NotificationDelegateState` maps
  `shouldPresentNotification` (always true so banners show even when Lumina is
  frontmost), `didDeliverNotification`, and `didActivateNotification`
  (`NotificationActivation::from_raw` -> `RaiseWindow` on real clicks, `None` on
  `None`/unknown). Consecutive duplicate payloads are suppressed. All of this
  has host-runnable unit tests on Windows/Linux/macOS.
- `notifications_native.rs` (macOS-only) uses the legacy Foundation
  `NSUserNotificationCenter`/`NSUserNotification` APIs exposed by the existing
  `objc2-foundation` dependency default features; no new crate or manifest
  feature is required. `install(sender)` only stores the command sender and
  performs no AppKit calls. The first `notify_track_change_with_outcome`/
  `notify_track_change` call lazily runs the setup checks, installs and retains
  a `define_class!` `NSUserNotificationCenterDelegate`
  (`LuminaNotificationDelegate`) so clicks send `PlatformCommand::Raise`,
  removes the previous delivered notification when `replace_previous`, sets
  title/informative text/stable identifier, attaches artwork best-effort and
  calls `deliverNotification`. There is no startup permission prompt. The
  existing `desktop_notifications` config (default false) already gates whether
  `lumina-ui` calls `PlatformBridge::notify_track_change`. `art_url` local paths
  are stat-checked (regular file, non-empty, `<= 32 MiB`) by the pure
  `notifications::decide_artwork_load`, decoded through `NSImage` and attached
  with the legacy `NSUserNotification.contentImage` property
  (`ARTWORK_PATH_SUPPORTED = true`). Missing, oversized or undecodable artwork
  logs and still delivers the metadata-only notification; duplicate suppression
  includes the artwork path so a late-arriving cover updates the same track.
- Wiring: `crates/lumina-app/src/macos.rs::install` stores the command sender
  with `notifications_native::install(sender.clone())`; the shared
  `PlatformBridge::notify_track_change` macOS arm and `shutdown` cleanup call
  landed in PR #126 (Compass-owned shared platform files). Runtime permission/
  delivery remains **UNVERIFIED**. The `UNUserNotificationCenter`
  replacement still requires adding `objc2-user-notifications` (already
  present transitively in `Cargo.lock`) to the target dependency table and
  signed bundle/permission UX approval; it is intentionally not added here.
- **UNVERIFIED (real macOS runtime):** notification permission behavior,
  Notification Center banner delivery for signed/unsigned app bundles,
  `NSUserNotification` behavior on current macOS, cover-artwork rendering via
  `contentImage`, click-to-Raise activation, replacement/removal of prior
  notifications, duplicate suppression across UI ticks, and
  Automation/no-automation behavior need manual Mac verification. Host tests
  exercise the pure state machine/artwork policy only; `notifications_native`
  compiles on macOS CI but is not executed against AppKit on the host.

### Power actions — implemented in Tiller modules and wired in PR #126; runtime unverified

- `power.rs` (in `crates/lumina-platform/src/macos/`, pure std-only) defines
  `MacPowerAction::{Suspend, Shutdown, LockScreen}` with stable labels,
  descriptions and `PowerStrategy` selection (`IokitSleep`,
  `AppleScriptSystemEvents`, `LoginFrameworkLock`); `applescript_source` maps
  Suspend/Shutdown to `System Events` sleep/shut down sources; `map_call_result`/
  `map_kern_return`/`format_power_error` produce clean non-fatal error strings
  and `KERN_SUCCESS` mapping. Host unit tests cover strategy/action mapping,
  AppleScript sources, error formatting and IOKit return mapping.
- `power_native.rs` (macOS-only) preserves the shared
  `Result<(), PlatformError>`/`PlatformError::Other` contract and adds
  `shutdown`:
  - `suspend_blocking`/`suspend` dynamically resolve `IOPMFindPowerManagement`/
    `IOPMSleepSystem` from IOKit via `dlopen`/`dlsym` (no link-time dependency
    on private symbols), call `IOPMSleepSystem` and check the returned
    `kern_return_t` with `map_kern_return`; if the symbols/port are unavailable
    they fall back to an `NSAppleScript` `System Events` sleep request. No
    helper binary is spawned.
  - `lock_screen_blocking`/`lock_screen` dynamically resolve
    `SACLockScreenImmediate` from `login.framework` and call it; a missing
    symbol returns a clean `PlatformError::Other`.
  - `shutdown_blocking`/`shutdown` (extra macOS-native equivalent beyond the
    shared `PowerAction` enum) run the pure AppleScript source through
    `NSAppleScript` and inspect the AppleScript error dictionary
    (`NSAppleScriptErrorMessage`).
  - Playback-aware idle sleep inhibition remains the existing
    `idle_inhibit.rs`/`idle_inhibit_native.rs`
    `IOPMAssertionCreateWithName("PreventUserIdleDisplaySleep")` lifecycle
    (unchanged here; see "Idle inhibition" above).
- Wiring: `crates/lumina-platform/src/power.rs` delegates macOS
  `suspend`/`lock_screen`/`suspend_blocking`/`lock_screen_blocking` to
  `crate::macos::power_native` (landed via Compass-owned shared platform files
  in PR #126). The sleep-timer UI calls these shared entry points, so the
  native adapters are active in code; runtime/device behavior remains
  **UNVERIFIED** until checked on a Mac.
- **UNVERIFIED (real macOS runtime):** IOKit symbol availability and permission
  outcomes for `IOPMSleepSystem`, AppleScript Automation consent/errors for
  System Events sleep/shut down, `login.framework` `SACLockScreenImmediate`
  availability/entitlement behavior and lock success, clean denial/error
  reporting, and actual sleep/lock/shutdown behavior all require manual Mac
  verification. Private/legacy dependency use should be re-reviewed before
  signed distribution.

## Video bridge plan

### libmpv and hardware decoding

- libmpv is the playback backend on macOS as on Linux. The cross-platform
  software renderer (`MPV_RENDER_API_TYPE_SW` with BGRA8
  `VideoFrame`/`FrameExchange`) remains the shipping fallback; since PR #139
  the macOS engine tries the landed `MacRenderer` (Metal/IOSurface EDR) by
  default and falls back to `SwRenderer` when `LUMINA_RENDERER=sw`/
  `force_software_renderer` is set or setup fails (real-Mac GPU/Metal/EDR
  runtime remains **UNVERIFIED**). `HwDecMode::AutoSafe` passes libmpv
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
  `8d85e37` (`Cross-platform compile` run 50480398033). For development/CI, Homebrew mpv is the approved convenience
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
- **Item 37 update (Tiller, implemented in owned files; wired in PR #139;
  runtime UNVERIFIED):**
  `crates/lumina-backend-mpv/src/renderer_macos.rs` and the host-runnable pure
  policy `crates/lumina-platform/src/macos/render_policy.rs` implement the
  approved macOS GPU/HDR renderer path: libmpv `hwdec=videotoolbox-copy`
  10-bit P010 decode negotiation, OpenGL-rendered IOSurface-backed FBO, and
  IOSurface -> `MTLTexture` -> `CAMetalLayer` EDR presentation with HDR10/PQ
  and HLG metadata. Chord's shared module/engine wiring landed in PR #139, so
  cargo/macOS CI compile `renderer_macos.rs`; macOS tries `MacRenderer` by
  default and keeps `SwRenderer` as the `LUMINA_RENDERER=sw`/setup-failure
  fallback. Native-path runtime behavior remains **UNVERIFIED** until checked
  on a Mac. The `docs/ARCHITECTURE.md` roadmap entry
  `CVPixelBuffer` -> `gpui::surface()` zero-copy remains the long-term
  direction only.

#### Renderer architecture (`renderer_macos.rs`)

- **libmpv decode path:** the renderer keeps libmpv as the decoder and
  preserves the configured `hwdec` mode (`AutoSafe`/`auto-safe`,
  `HwDecMode::VideoToolbox`/`videotoolbox-copy`, `Off`/`no`) as the fallback
  baseline. When HDR negotiation selects the 10-bit P010 decode format
  (`DecodeFormat::P010VideoRange`/`P010FullRange`) and the configured mode is
  not `no`/`off`, it sets `hwdec=videotoolbox-copy`; SDR fallback restores the
  configured value. P010/BGRA8 pixel-format selection and color/range parsing
  are pure policy (`SourceColorInfo::from_mpv`, `choose_decode_format`,
  `PixelFormatPlan`), not hardcoded in FFI glue.
- **OpenGL/IOSurface target:** a CGL 3.2 Core offscreen context and libmpv's
  OpenGL render API (`MPV_RENDER_API_TYPE_OPENGL`) render into an FBO whose
  texture is backed by an IOSurface (`CGLTexImageIOSurface2D`). SDR uses a
  `32BGRA` IOSurface (`BGRA8`/`MTLPixelFormatBGRA8Unorm`); HDR10/HLG uses a
  `64RGBAHalf` IOSurface (`RGBA16Float`) so the EDR output carries the
  negotiated HDR range. Pixel-format/color-space mapping lives in
  `render_policy::pixel_format_plan`.
- **IOSurface -> Metal EDR presentation:** the same IOSurface is wrapped as an
  `MTLTexture` with
  `newTextureWithDescriptor:iosurface:plane:` and blitted to a
  `CAMetalLayer` drawable (`copyFromTexture:toTexture:` +
  `presentDrawable:`). The layer is configured with
  `setDevice:`, `setPixelFormat:`, `setFramebufferOnly:NO` (the blit encoder
  writes the drawable texture; a framebuffer-only drawable only permits
  render-target/attachment use), `setDrawableSize:`,
  `setWantsExtendedDynamicRangeContent:`, `setColorspace:` and
  `setEDRMetadata:`. HDR10 uses `kCGColorSpaceITUR_2100_PQ` and
  `CAEDRMetadata.HDR10MetadataWithMinLuminance:maxLuminance:opticalOutputScale:`
  (0.0 / 1000.0 / 1.0 default); HLG uses `kCGColorSpaceITUR_2100_HLG` and
  `CAEDRMetadata.HLGMetadata`; SDR uses `kCGColorSpaceSRGB` and no EDR
  metadata. The renderer owns an internal offscreen `CAMetalLayer` fallback;
  `MacRenderer::attach_presentation_layer` binds a caller-owned UI layer for
  on-screen EDR presentation and refreshes the display probe, while detaching
  (null) clears the external pointer immediately and restores the owned
  internal layer (the caller may release the layer after detaching).
  **No GPUI layer wiring exists yet.** Without an attached external layer the
  default path only configures the internal layer and wraps the IOSurface as
  an `MTLTexture`; `present` returns before `nextDrawable`/blit/present, so the
  IOSurface -> Metal blit handoff is **not** exercised offscreen. EDR
  passthrough is also gated on an attached layer: until then negotiation stays
  SDR/tone-mapped so the BGRA8 readback never receives clipped PQ/HLG data.
  `MacRenderer::capabilities()` derives its report from the live attachment,
  EDR-downgrade and fatal state through `runtime_capability_report`, so this
  default detached path does not advertise HDR/EDR/10-bit output; connecting a
  real GPUI `CAMetalLayer` remains a Chord/Prism/Compass integration item.
- **mpv color options:** when the negotiated plan changes, the renderer sets
  `target-prim`, `target-trc`, `tone-mapping`, `hdr-compute-peak` and
  `target-colorspace-hint` (`bt.709`/`bt.709` for SDR; `bt.2020`/`pq` or
  `hlg`/`hint=yes` for EDR passthrough) and logs debug negotiation output.
  The user's configured `tone-mapping` operator is preserved for SDR fallback.
- **UI frame contract:** each rendered frame is read back synchronously from
  the FBO as RGBA8, swizzled to BGRA8 with opaque alpha and published as a
  `VideoFrame::Bgra8` to the shared `FrameExchange`, so the current GPUI
  canvas and headless tests continue to receive the existing frame contract.
  Stale GL errors are cleared before the readback block and
  `mpv_render_context_report_swap` runs after every readback attempt (including
  errors), matching `renderer_egl`. Without an attached external layer the
  negotiated plan stays SDR/tone-mapped, so this default BGRA8 readback is
  never clipped PQ/HLG data; once an external layer is attached the EDR plan
  is active and that layer is the presentation target, while the BGRA8
  readback remains a compatibility feed for the existing canvas (it is not a
  PQ/HLG-to-sRGB conversion). No new GPU image is published to GPUI, so the
  `drop_image` invariant is unchanged; a future UI EDR integration should
  attach the layer and extend the shared frame contract through
  Compass/Prism rather than changing it ad hoc.
- **Post-setup failure handling:** `MacRenderer::new` setup failures still
  return a mapped error string for `SwRenderer` fallback. Once running,
  recoverable EDR/layer/metadata failures (`RenderFallback::DowngradeToSdr`)
  log once and renegotiate/recreate the target as SDR/tone-mapped; if the SDR
  retry fails or an unrecoverable target-creation error occurs
  (`IosurfaceCreateFailed`, `IosurfaceBindFailed`,
  `MetalTextureFromIosurfaceFailed`, `UnsupportedPixelFormat`, ...), the
  renderer records a fatal error logged once (`MacRenderer::fatal_error()`)
  and stops publishing frames (`render` returns `Ok(())` after the triggering
  error) instead of looping per-frame warnings. Frame render failures still
  return a clean per-frame error; `resize` clamps dimensions to `2..=8192`
  like `renderer_sw`/`renderer_egl` (0-size minimized/hidden updates clamp to
  the minimum instead of failing).
- **Renderer selection (wired in PR #139; runtime UNVERIFIED):** Chord's
  shared engine wiring adds `#[cfg(target_os = "macos")] pub mod
  renderer_macos;`, a macOS-target `lumina-platform` dependency in
  `crates/lumina-backend-mpv/Cargo.toml` (workspace crate, no new external
  crate/lockfile package), `RendererKind::Metal` (`"Metal (IOSurface EDR)"`,
  `is_gpu() == true`), a cfg-gated `Renderer::Metal(MacRenderer)` variant and
  a macOS arm in `create_renderer`: `LUMINA_RENDERER=sw`/
  `force_software_renderer` uses `SwRenderer`; otherwise `MacRenderer::new(...)`
  is tried and any setup failure logs a warning and falls back to `SwRenderer`.
  Linux/Windows behavior and the shared software renderer are unchanged. The
  wiring is on `main`; real-Mac GPU/Metal/EDR behavior remains **UNVERIFIED**.

#### HDR mode negotiation and configuration

- **Preference:** `LUMINA_MACOS_HDR` selects the macOS HDR policy:
  `auto` (default), `sdr`, `hdr10` (aliases `hdr`, `pq`), `hlg`, or `off`
  (alias `disabled`), case-insensitive. Invalid values log a warning and fall
  back to `auto`. `MacRendererOptions` also accepts explicit
  `HdrPreference`, `allow_edr` and `tone_mapping` for embedding/tests.
- **Pure policy:** `crates/lumina-platform/src/macos/render_policy.rs` holds
  all platform-independent decisions and is unit-tested on Windows/Linux/macOS
  hosts:
  - `HdrPreference`, `parse_hdr_preference`, `hdr_preference_from_env_value`,
    `SourceColorInfo::from_mpv` (`video-params/gamma`, `primaries`,
    `pixelformat`, `colorlevels`), `SourcePixelFormat`, `TransferFunction`,
    `ColorPrimaries`, `ColorRange`.
  - `DisplayCapabilities` constructors and `supports_mode` for SDR / HDR10 /
    HLG / EDR / Metal availability; `RendererImplementation` explicit
    implementation state (`software_baseline` vs `native_metal_edr`).
  - `negotiate_hdr` / `decide_tone_map_fallback` decision matrix:
    `decide_tone_map_fallback` is the single source of truth used by
    `negotiate_hdr` (verified by tests across all preferences/displays/sources).
    SDR or unknown transfer stays SDR with no tone mapping; PQ maps to HDR10
    and HLG maps to HLG when the native path, EDR, Metal, display support and
    an attached presentation layer/EDR allowance exist; forced `hdr10`/`hlg`
    can convert between PQ/HLG when the target display supports the requested
    mode; forced `sdr`/`off` on an HDR source always returns `ToneMapToSdr`
    with `ForcedSdr`/`HdrDisabled` (never `Passthrough`) and tone-maps using
    the configured operator. Fallback to SDR tone mapping is selected with an
    explicit `NegotiationReason` when the native renderer path is
    unimplemented, EDR is disallowed, Metal is unavailable, the display lacks
    EDR, or the requested HDR10/HLG mode is unsupported.
  - `pixel_format_plan` / `choose_decode_format` / `output_color_space` /
    `edr_metadata_for` / `MpvColorOptions` map P010 vs BGRA8 decode,
    `32BGRA` vs `64RGBAHalf` IOSurface, Metal pixel formats
    (`BGRA8Unorm`, `RGBA16Float`, `BGRA10_XR`, P010 plane formats), CG
    colorspace names and `EdrMetadataMode`.
  - `PresentationLayerState` pure attach/detach lifecycle (`attach_external`,
    `detach` clears the external binding, `has_configured_layer`,
    `should_use_edr`) backing the native presenter's owned-internal-layer
    fallback.
  - `RenderErrorCode`/`RenderStage`/`RenderFallback`/`map_render_error`,
    `map_iosurface_status`, `map_corevideo_status`, `map_mpv_render_status`,
    `sanitize_dimensions` map native failures into clean non-fatal messages and
    fallback actions. `sanitize_dimensions` clamps 0/tiny to `2` and oversized
    to `8192` (matching SW/EGL; it no longer rejects 0x0).
- **EDR probe (native):** `probe_display_capabilities` checks
  `MTLCreateSystemDefaultDevice()` and `CAEDRMetadata` availability/factories,
  then queries `NSScreen.screens` for
  `maximumPotentialExtendedDynamicRangeColorComponentValue` /
  `maximumExtendedDynamicRangeColorComponentValue` and requires headroom
  `> 1.0` before reporting EDR/HDR10/HLG support. SDR-only displays therefore
  report `metal_without_edr()` and the policy selects the tone-map fallback.
  The probe is refreshed when an external layer is attached. Calling AppKit
  `NSScreen` from the render thread and real multi-display/headroom behavior
  remain UNVERIFIED.

#### Capability and `ParityFeature` reporting

- `capability_report(implementation)` /
  `macos_capability_report(implementation)` /
  `macos_parity_capabilities(implementation)` take an explicit
  `RendererImplementation` input and report honest flags (there is no
  unconditional native declaration; callers pass the implementation actually
  wired/active, e.g. `software_baseline()` for the SW fallback while the
  native Metal/EDR implementation requires the attached EDR presentation path):
  - `hdr` is true only when the native Metal/EDR path is implemented AND at
    least one HDR output mode is implemented; `Hdr` is **never** derived from
    `ToneMapping`.
  - `ten_bit_decode` (VideoToolbox copy-back P010 implemented) and
    `ten_bit_output` (native EDR/10-bit surface implemented) are reported
    separately; `metal_gpu_path` and `edr_output` are separate flags.
  - The software baseline reports `tone_mapping = true` but `hdr = false`,
    `ten_bit_decode = false`, `ten_bit_output = false`; its parity set is
    `[ToneMapping]`. The native implementation reports HDR10+HLG+EDR+Metal+
    10-bit decode/output and parity `[ToneMapping, Hdr]`.
- `MacRenderer::capabilities()` now reports the live runtime state through
  `render_policy::runtime_capability_report` / `RendererRuntimeState`
  (audit follow-up): EDR/HDR10/HLG/10-bit-output require an external
  presentation layer attached, no EDR downgrade and a display probe supporting
  the mode; a fatal target error reports the safe software baseline. With no
  attached `CAMetalLayer` (the shipping app today) it advertises the native
  renderer/SDR tone-mapping path without HDR/EDR output. Wiring the live
  report into host/UI capability surfaces is still a later optional
  Compass/Chord item; GPUI `CAMetalLayer` attachment remains out of scope.
  Shared parity docs (`docs/PARITY.md` etc.) are Beacon-owned.

#### Verification and UNVERIFIED runtime notes

- **Host unit tests (verified locally on Windows and macOS/Linux CI):**
  `cargo test -p lumina-platform --locked` runs the pure `macos::render_policy`
  tests covering negotiation, preference parsing, source/format mapping,
  fallback matrix/forced-SDR regressions, capability/parity honesty including
  runtime layer/downgrade/fatal state, presentation-layer lifecycle guards,
  error/fallback mapping and dimension clamping. `cargo fmt --all -- --check`
  and `cargo check --workspace --all-targets --locked` are run on the host.
- **Apple-target type-check (historical pre-PR #139 harness):** before the
  shared module declaration/manifest wiring landed, `renderer_macos.rs` was
  type-checked against `x86_64-apple-darwin` with a temporary Cargo harness
  using the real workspace `tracing 0.1.45`, `libmpv2 7.0.1`,
  `libmpv2-sys 4.0.1` and real `render_policy.rs` (only the
  `lumina-core`/`frame`/`platform` glue was shimmed). On current `main` the
  module is in the cargo module graph and compiled by macOS CI; no macOS
  binary is linked or run locally here.
- **CI:** `macOS compile check` (cross-platform.yml) verifies the workspace
  compile and headless SW tests on `macos-15`; since PR #139 it compiles
  `renderer_macos.rs` through the normal workspace build. `MacRenderer::new`
  setup failures fall back to `SwRenderer`; frame errors map to clean
  warnings; real-Mac HDR/EDR/VideoToolbox runtime remains **UNVERIFIED**.
- **UNVERIFIED on real macOS hardware (all need owner Mac validation):**
  - Real VideoToolbox hardware decode with `hwdec=videotoolbox-copy`,
    `auto-safe` and `videotoolbox-copy` 10-bit P010 output and observed
    `hwdec-current` values.
  - Actual 10-bit HDR output to an HDR display: PQ/HDR10 and HLG appearance,
    brightness/color correctness, `CAMetalLayer` EDR presentation and
    `CAEDRMetadata`/colorspace handling.
  - IOSurface-backed OpenGL FBO -> `MTLTexture` -> Metal blit handoff,
    `setFramebufferOnly:NO` drawable blit behavior,
    `attach_presentation_layer`/detach lifecycle (external layer released after
    detach must not be dereferenced), integration with a real GPUI/Metal view,
    frame lifetime/synchronization and `waitUntilCompleted` performance.
  - `probe_display_capabilities` `NSScreen` EDR/headroom detection on SDR,
    HDR10 and HLG displays and multi-display setups (including AppKit calls on
    the render thread), tone-map fallback quality, `LUMINA_MACOS_HDR`
    overrides, SDR downgrade/fatal setup failure behavior, resize/fullscreen/
    occlusion behavior, GPU memory stability and 4K60/performance.
  - GL readback orientation/color parity with the SW renderer (SDR/tone-mapped
    path before a layer is attached) and absence of black/corrupt frames on
    Apple Silicon and Intel Macs.
  - Until a real Mac run records evidence, none of the above may be reported
    as passing; they remain **UNVERIFIED**.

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
  included because core discovers external subtitles. On current `main`
  (`8d85e37`) `PlatformCommand::OpenPaths` is classified by `route_open_paths`
  in `crates/lumina-ui/src/player/pump.rs`: `.m3u`/`.m3u8` opens go to
  `import_m3u_file`, standalone subtitles attach via `add_external_subtitle`
  when media is already active (otherwise the open-media-before-subtitles OSD
  hint), and mixed media+subtitle opens defer attachment until the media
  loads. Screen the actual Finder/LaunchServices behavior and roles/ranks on a
  real Mac; see the P1/P2 acceptance matrices and runbooks.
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
| `crates/lumina-platform/src/macos/**` | Tiller | Pure decision modules merged in PR #20; native adapters merged in PR #27. Item 17 adds pure+native `menu_bar*`, `notifications*` and `power*` modules with host-runnable tests; Item 37 adds pure `render_policy.rs` + host tests and declares it in Tiller-owned `mod.rs`. Shared `lib.rs`/`power.rs` wiring landed in PR #126 (Compass-owned shared platform files); runtime remains **UNVERIFIED**. |
| `crates/lumina-platform/src/lib.rs`, `Cargo.toml`, shared `ipc.rs`/`power.rs`/`dialog.rs` | Compass | macOS target dependencies merged PR #23; PlatformBridge macOS fields/start/update/shutdown and always-on-top dispatch merged PR #30; macOS menu bar/notification/power wiring merged PR #126. Shared platform files remain Compass-owned. |
| `crates/lumina-backend-mpv/Cargo.toml`, `src/lib.rs`, `src/engine/**`, `src/frame.rs` | Chord | Shared playback-engine core on `main`, with `platform_hwdec_capabilities()` static reporting. Tiller-owned `src/renderer_macos.rs` (Item 37) is landed and wired in PR #139 (cfg module declaration, macOS-target `lumina-platform` dependency, `RendererKind::Metal`/`Renderer::Metal` and `create_renderer` arm); `SwRenderer` fallback remains, and real-Mac HDR/EDR/VideoToolbox runtime is **UNVERIFIED**. |
| `crates/lumina-app/src/main.rs`, `Cargo.toml` | Compass | Shared entry/wiring is Compass-owned: macOS startup `mod macos`/`macos::install` wiring merged PR #30; `crates/lumina-app/src/macos.rs` (GPUI open/reopen hook, menu bar status item creation and notification sender registration) is Tiller-owned and merged PR #27/Item 17. `main.rs`/app `Cargo.toml` need no changes. |
| `crates/lumina-core/**` (`HwDecMode::VideoToolbox`, capability query, helper-binary lookup, path/URI fixes) | Compass | `VideoToolbox`, `HwDecCapabilities::hwdec_capabilities()`, PATH-independent helper lookup merged PR #23; UI/controller/config/snapshot capability filtering merged PR #46. Further shared changes requested via Helm. |
| `crates/lumina-ui/**` | Prism | Shared GPUI UI (controls, modals, i18n, theme); hwdec capability filtering merged PR #46; macOS-specific UX requests go through Helm -> Prism. |
| `.github/workflows/**`, `.github/scripts/**` | Beacon / Anchor / Tiller / Helm | Shared `ci.yml`/`cross-platform.yml`/`ohos.yml`/`quality.yml` workflows and quality gates are Beacon-owned (cross-platform workflow on main via PR #14 `47a03aa`, macOS job extended via PR #32 `6b12114`, iOS simulator LuminaCoreKit XCTest added #119); Anchor owns `release-linux.yml` and `.github/scripts/check-release-versions.sh`; Tiller owns the unsigned `.github/workflows/release-macos.yml` skeleton added in Item 104 (`workflow_dispatch` only, SHA-pinned actions, no secrets/signing/release publication). Shared CI changes go via Helm -> Beacon. |
| Certificates, notarization credentials, CI permission/secret changes, new dependencies, Homebrew tap creation, release publication | Helm / owner | Explicit approval gate; signing custody and first manual release are owner-approved decisions, no secrets/tap/release publication are created yet, and only the unsigned workflow skeleton exists. |

### Shared change status

Completed shared changes on `main`:

1. **macOS CI job extension** — PR #32 (`6b12114`): Homebrew `mpv`/`ffmpeg` install plus headless SW tests for `lumina-platform` and `lumina-backend-mpv`, keeping the workspace compile check.
2. **Platform module/declaration, target deps and dispatch wiring** — PR #23 (`be31bc6`) and PR #30 (`cdd62c3`): `pub mod macos` test gating, `PlatformBridge` macOS fields/start/update/shutdown, always-on-top wrapper, and app startup hook.
3. **Hardware-decode contract and helper lookup** — PR #23 (`be31bc6`): `HwDecMode::VideoToolbox`, `PlaybackBackend::hwdec_capabilities()`, static macOS `[AutoSafe, VideoToolbox, Off]` reporting, and PATH-independent helper lookup. **UI capability filtering** — PR #46 (`0159ea1`): menus/Settings/profiles filtering and unsupported persisted mode normalization/resolution.
4. **macOS app open/reopen hook** — PR #27 (`40ee13a`) and PR #30 (`cdd62c3`): `crates/lumina-app/src/macos.rs`, GPUI `on_open_urls`/`on_reopen` registration and `main.rs` wiring.

Remaining shared change requests (for Helm and the owning shared leads):

> Current main update (2026-12-19): the Item 37 renderer wiring (PR #139, Chord-owned
> `lumina-backend-mpv`) and Item 17 menu bar/notification/power wiring (PR #126, Compass-owned
> shared platform files) described in items 1 and 3 below have landed; those items retain the
> original request detail for reference. Further shared changes follow current ownership:
> `lumina-core`/`lumina-platform`/`lumina-app`/root manifests -> Compass, `lumina-ui` -> Prism,
> `lumina-backend-mpv` core -> Chord, shared CI/docs -> Beacon.

1. **Item 37 macOS renderer wiring (landed via Chord in PR #139; original request detail
   below):**
   - `crates/lumina-backend-mpv/src/lib.rs`: add
     `#[cfg(target_os = "macos")] pub mod renderer_macos;`.
   - `crates/lumina-backend-mpv/Cargo.toml`: add macOS-target
     `lumina-platform.workspace = true` (workspace crate path only; no new
     external crate or `Cargo.lock` package).
   - `crates/lumina-backend-mpv/src/engine/mod.rs`: add
     `RendererKind::Metal` (`"Metal (IOSurface EDR)"`, `is_gpu() == true`),
     cfg-gated `Renderer::Metal(MacRenderer)` import/variant/arms with the
     existing lifetime parameter, narrow the non-Linux `Lifetime`/generic
     fallback cfgs to exclude `target_os = "macos"`, and add the macOS arm in
     `create_renderer` that calls
     `unsafe { MacRenderer::new(mpv, width, height, make_render_notifier(...)) }`,
     falling back to `SwRenderer` on error (or immediately when
     `force_software_renderer`/`LUMINA_RENDERER=sw`). Exact request text is
     preserved on item 37 and in the Item 37 PR description.
   - Optional later Compass item: consume
     `lumina_platform::macos::render_policy::macos_parity_capabilities(implementation)`
     in host capability reporting with the real wired/runtime implementation
     state. No `lumina-app` manifest or UI toggle change is required for the
     renderer PR.
2. Keep the current cross-platform macOS CI job green; any future extension of
   it (for example `lumina-app` tests or packaging smoke runs inside
   `cross-platform.yml`) still requires Helm/Compass approval. The unsigned
   `release-macos.yml` skeleton exists but has not been dispatched; enabling
   tag triggers, signing/notarization, GitHub Release publication and cask/tap
   publication require owner/Helm approval after credentials, bundled dependency
   policy and Homebrew tap decisions are settled.
3. Item 17 shared wiring for the Tiller macOS P2-gap modules (landed via Compass in PR #126;
   original request detail below):
   - `crates/lumina-platform/src/lib.rs` `PlatformBridge::update` macOS arm:
     stop discarding `tray`/`playlist` and call
     `macos::menu_bar_native::update_from_shared(tray.window_visible,
     snapshot.status == PlaybackStatus::Playing, &snapshot.title,
     metadata.and_then(|meta| meta.artist.as_deref()).or(artist),
     metadata.and_then(|meta| meta.album.as_deref()).or(album), tray.labels)`.
   - `PlatformBridge::shutdown` macOS arm: call
     `macos::menu_bar_native::shutdown()` and
     `macos::notifications_native::shutdown()`.
   - `PlatformBridge::notify_track_change`: add a `#[cfg(target_os =
     "macos")]` arm calling
     `macos::notifications_native::notify_track_change(title, artist, album,
     now_playing_fallback, art_url)` and narrow the non-Linux/Windows fallback
     `let _ = (...)` to exclude `target_os = "macos"`.
   - `crates/lumina-platform/src/power.rs`: add macOS arms for `suspend`/
     `lock_screen` delegating to
     `crate::macos::power_native::{suspend, lock_screen}` and in
     `suspend_blocking`/`lock_screen_blocking` delegate to
     `crate::macos::power_native::{suspend_blocking, lock_screen_blocking}`,
     narrowing the existing non-Linux/Windows `PlatformError::Other` stubs to
     exclude `target_os = "macos"`.
4. Any shared `lumina-core` changes for macOS window chrome, fullscreen/Spaces or
   menu-bar strings go through Helm -> Compass; shared `lumina-ui` changes go through
   Helm -> Prism.

## Verification levels

Per the Helm ruling, macOS work is verified at three distinct levels. The
current status is:

| Level | Scope | How | Current status |
| :--- | :--- | :--- | :--- |
| (a) Linux static/parse checks | `packaging/macos/validate-static.sh`: `bash -n` on scripts; plists parsed via `python3`/`plistlib` with key/type assertions (and `plutil -lint` on macOS); document-type extensions checked against `crates/lumina-core/src/playlist.rs`; lowercase macOS bundle id checked in `Info.plist`/cask zap paths/`build-app.sh` and recorded in `docs/MACOS.md`/`packaging/macos/README.md`; P1/P2 acceptance matrix/runbook markers, all six `P1-1`..`P1-6` and `P2-1`..`P2-6` rows/sections with expected-result/evidence fields and P2 UNVERIFIED markers checked; cask template render/SHA checks; `release-macos.yml` action full-SHA/no-secrets/reference checks and YAML parse when PyYAML available; `build-app.sh` dummy assembly with rendered Info.plist assertions; pure-Rust macOS decision-module unit tests (`cargo test -p lumina-platform --locked`) via `#[cfg(any(target_os = "macos", test))]`, including P2 Now Playing publisher edge cases, Item 17 menu bar/notification/power pure tests, and audit-follow-up notification artwork policy/fallback and renderer runtime capability-state tests | `packaging/macos/validate-static.sh` (documented in `packaging/macos/README.md`); release workflow also calls it; pure module tests run on Linux/Windows | **Verified on Linux** for the packaging skeleton, unsigned workflow static checks (Item 104/PR #71), bundle-id/P1/P2 documentation checks (Item 116/127) and pure macOS modules (see PR #17/#20/#23 validation evidence and Item 127 local results); Ruby is absent locally so rendered cask Ruby syntax is unverified; `shellcheck`/`plutil`/`lipo`/`hdiutil` are unavailable on Linux |
| (b) GitHub macOS CI compile/unit/headless-SW | `cargo check/test` on macOS runner, including headless software-renderer playback tests for `lumina-platform` and `lumina-backend-mpv` plus macOS-target native adapter unit tests (`now_playing_native` dispatch/track-slot, idle/always-on-top, menu-bar command/label mapping, notification install/shutdown idempotence, power strategy mapping); Item 37 adds pure `macos::render_policy` tests that also run on Windows/Linux, and PR #139 wired `renderer_macos.rs` into the shared engine so macOS CI compiles it; `.github/workflows/release-macos.yml` is a manual `workflow_dispatch` unsigned packaging skeleton (not yet dispatched); no `lumina-app` tests or shared-workflow packaging smoke | `.github/workflows/cross-platform.yml` macOS job on `macos-15` (PR #14, extended by PR #32 `6b12114`): `cargo check --workspace --all-targets --locked`; Homebrew `mpv`/`ffmpeg`; `LUMINA_RENDERER=sw` + `LIBRARY_PATH`/`DYLD_FALLBACK_LIBRARY_PATH=$HOMEBREW_PREFIX/lib` running `cargo test -p lumina-platform --locked` and `cargo test -p lumina-backend-mpv --locked`. `.github/workflows/release-macos.yml` (Item 104/PR #71) statically validates packaging metadata then builds/uploads unsigned `.app` zip + DMG artifacts on `macos-15`; no secrets/signing/release publication | **Verified on macOS CI** (recorded at `main` `8d85e37`, `Cross-platform compile` run 50480398033 on 2026-12-19; `CI` run 50480398042, `OHOS` run 50480398134 and `Quality gates` run 50480398047 also passed): the macOS compile check job passed including `Cargo test headless (macOS)`. Earlier green runs include `61864be` and PR #141's headless smoke accepting `RendererKind::Metal`. `lumina-app` tests, `build-app.sh`/`build-dmg.sh` smoke on macOS and GPU/Metal/VideoToolbox hardware behavior remain unverified on CI (`build-dmg.sh`/`sign-and-notarize.sh` were only syntax/help/refusal-checked on Linux). The unsigned `release-macos.yml` skeleton has not been dispatched on a macOS runner, so its packaging/DMG/artifact steps are unverified. Since PR #139, `renderer_macos.rs` is in the cargo module graph and compiled by macOS CI; its real-Mac HDR/EDR/VideoToolbox behavior and notification artwork rendering remain **UNVERIFIED**. |
| (c) Owner manual checklist on real Mac | P1-1..P1-6, P2-1..P2-6 and P3 acceptance runbooks (open file/URL, playback controls, audio/subtitle track selection, settings persistence, fullscreen, playlist; subtitles, library, history/playlists, theme/i18n, Mini Player, Now Playing/media-key session; P3 advanced subtitle tools, audio engine, video transforms/crop/rotate/deinterlace, HDR/tone mapping/color, GLSL filters, seek thumbnails, danmaku, yt-dlp, ffmpeg export, playback profiles and sleep timer/watch stats), GUI launch, SW rendering, menu bar Show/Hide/play/next/prev/quit (implemented module, runtime unverified), idle inhibition, always-on-top, Apple Event file open/single instance/LaunchServices, CLI IPC forwarding, notifications permission/delivery/click behavior, native suspend/lock-screen/shutdown actions, VideoToolbox decode, Item 37 `renderer_macos.rs` HDR/EDR/Metal/IOSurface presentation and tone-map fallback (implemented module wired in PR #139, runtime UNVERIFIED), deferred GPUI EDR layer/zero-copy GPU rendering, and Gatekeeper launch of the notarized DMG | Owner hardware checklist and P1/P2 acceptance runbooks (see [P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified), [P2 manual verification runbook](#p2-manual-verification-runbook-owner-mac-unverified) and [macOS verification checklist](#macos-verification-checklist) below) | **Unverified/deferred**: owner has no Mac hardware and signing credentials are held by the owner; all runtime checks await a Mac |

Explicitly unverified items: interactive macOS GUI/GPUI window creation and
client titlebar behavior; all P1-1..P1-6 runtime acceptance flows (open
file/URL via CLI/Finder/IPC, playback controls/media keys, audio/subtitle track
selection, settings/window persistence, fullscreen, playlist UI/persistence);
all P2-1..P2-6 runtime acceptance flows (subtitle discovery/attach/delay/styling,
library scanning/filtering/playback/persistence, history/playlists/M3U,
theme/i18n switching and macOS system locale/appearance behavior, Mini Player
controls/restore/fullscreen interaction, Control Center/Now Playing/media-key
session updates and cleanup); `rfd` dialogs on macOS; VideoToolbox hardware decode and `hwdec-current` values;
all P3 acceptance flows (advanced subtitle tools/font probe, audio engine, video transforms/crop/rotate/deinterlace, HDR/tone mapping/color, GLSL shaders/mpv-only filters, seek thumbnails, danmaku, yt-dlp, ffmpeg export, playback profiles, sleep timer/watch stats);
Item 37 `renderer_macos.rs` real-Mac Metal/EDR rendering, IOSurface/Metal handoff, 10-bit P010 VideoToolbox-copy decode, `CAMetalLayer` EDR/PQ/HLG metadata and GPU/color/HDR behavior (module compiled by macOS CI since PR #139; live capability reporting now reflects detached/downgraded/fatal state, but real-Mac presentation and GPUI layer attachment remain unverified);
menu bar
`NSStatusItem` appearance/actions (Tiller module implemented and wired in PR #126, runtime
unverified); macOS notifications
(`NSUserNotificationCenter` adapter implemented and wired in PR #126; local artwork decode/`contentImage` attachment added in the audit follow-up, runtime permission/delivery/artwork rendering
unverified); native suspend,
lock-screen and shutdown actions (Tiller modules implemented and wired in PR #126, runtime
unverified); Apple
Event/LaunchServices routing and reopen/single-instance behavior in a real app
bundle; helper discovery in a Finder-launched app; `hdiutil` DMG generation;
`.icns`/menu bar asset generation; cask Ruby syntax; code signing,
notarization, stapling and Gatekeeper assessment; distribution libmpv/codec
dylib rpath rewriting and linking.


## P1 acceptance matrix (Item 116)

Scope: the six macOS P1 acceptance areas for the pilot. Behavior/code paths
and automated checks below were initially audited against `main` `4143662`
and refreshed for the current `main` `8d85e37` without a Mac; every
runtime/GUI/hardware result stays **UNVERIFIED** until the owner
runs the [P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified)
on real Mac hardware. No row below claims runtime acceptance.

| ID | Area | Actual behavior on `main` (code references) | Automated / static coverage | Runtime status and known gaps |
| :--- | :--- | :--- | :--- | :--- |
| P1-1 | Open file / open URL | CLI `lumina-player [MEDIA]...` opens paths/URLs (`crates/lumina-app/src/main.rs`); relative paths resolve against cwd before IPC; `--enqueue`, `--hwdec`, `--software-render`; single local file opens supported siblings, directory scans direct supported media, CUE expands, missing/unsupported paths show OSD; `file:///` + `file://localhost/` decode, other `scheme://` stays URI; Ctrl+U URL modal + optional yt-dlp playlist resolver (`crates/lumina-ui/src/modals/dialogs.rs`); GPUI `on_open_urls`/`on_reopen` -> `macos::open_file::route_open_inputs` -> `OpenPaths { enqueue: false }` + `Raise`; `Info.plist` declares Video/Audio/Playlist/Subtitle doc types mirroring `lumina-core/playlist.rs`; Unix-socket IPC single-instance forward + launch-flag rejection (`crates/lumina-platform/src/ipc.rs`, `crates/lumina-app/src/main.rs`); `LUMINA_NO_IPC=1` standalone | `packaging/macos/validate-static.sh` checks plist doc types vs core extension constants and lowercase bundle id/cask; `cargo test -p lumina-platform --locked` runs pure `macos::open_file` route/normalization tests and Unix-socket IPC tests (macOS CI/Linux); shared core open/M3U tests run in Linux CI workspace tests; no Finder/LaunchServices/GUI automation | **UNVERIFIED (manual P1-1)**. Current `main` routes `PlatformCommand::OpenPaths` through `route_open_paths` (`crates/lumina-ui/src/player/pump.rs:2131-2195`), so Finder/CLI `.m3u`/`.m3u8` opens import and standalone subtitles attach once media is active (otherwise OSD hint), in addition to dialogs and drag-drop; runtime LaunchServices behavior remains unverified. Known gaps: no `CFBundleURLTypes`/custom URL scheme; `LSMultipleInstancesProhibited` not set; stale-socket cleanup/reopen/LaunchServices behavior need a real bundle |
| P1-2 | Playback controls | Shared keymap (`crates/lumina-ui/src/keymap.rs`, `crates/lumina-core/src/config.rs`) defaults: Space play/pause, Left/Right seek +/-5s, Shift+Left/Right +/-30s, Up/Down volume +/-5% (0..150 clamp), M mute, N/P next/previous, Ctrl+Q quit; all rebindable via `[keybindings]`/Settings Shortcuts; stage single-click toggles playback (deferred so double-click only toggles fullscreen), titlebar/HUD/context-menu transport controls, seek bar click/drag; `PlatformCommand`/`MPRemoteCommandCenter` handlers map media-key play/pause/toggle/next/previous/seek/skip +/-10/30s (`crates/lumina-platform/src/macos/now_playing*.rs`) | Shared keymap/controller tests in Linux CI workspace tests; pure `macos::now_playing` mapping tests and idle tests run Linux/macOS CI; macOS CI compile + headless SW `lumina-platform`/`lumina-backend-mpv` tests; no GUI automation | **UNVERIFIED (manual P1-2)**. Native macOS menu bar module implemented (`macos/menu_bar*.rs`; shared live-state update wiring landed in PR #126; runtime unverified); Control Center/media-key behavior unverified; mute is session-only, live speed adjustments are session-only unless saved via Settings, volume updates in-memory and is written on Settings save/clean shutdown |
| P1-3 | Audio / subtitle track selection | HUD Audio menu (`crates/lumina-ui/src/controls/menus.rs`) lists Off + `snapshot.audio_tracks`; Subtitles menu has visibility, prev/next cue, primary/subtitle lists (Off + tracks), secondary bilingual list filtered against primary, delay/scale/position controls, Load external subtitle dialog; `A` cycles audio Off->tracks, `V` cycles primary subtitle, `Shift+V` cycles secondary skipping primary; choosing the same primary/secondary clears the other (`crates/lumina-core/src/state/controller.rs`); Ctrl+Shift+P command palette lists direct track choices; Ctrl+I Media Info lists tracks; sidecar external subtitles auto-discover via libmpv `sub-auto=fuzzy` when `[subtitles] auto_load` (default true); previous audio/subtitle/secondary selections saved in resume entry and restored after MediaLoaded | Shared controller/UI track-menu tests in Linux CI; pure `macos::now_playing` tests Linux/macOS CI; macOS CI compile + headless SW tests; no GUI/libmpv track automation | **UNVERIFIED (manual P1-3)**. Track lists depend on libmpv `TracksUpdated`; embedded multi-track/external sidecar/drag-drop attach behavior and audible switching need real playback; standalone Finder/CLI subtitle opens route through `route_open_paths` and attach only when media is active (otherwise OSD hint), runtime unverified |
| P1-4 | Settings persistence | `Config` (`crates/lumina-core/src/config.rs`) persisted as atomic-rename TOML `config.toml` (0600 on Unix) under `directories::BaseDirs` (macOS expected `~/Library/Application Support/lumina-player/config.toml`; `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` override); Settings modal validates/saves via `PlaybackController::update_config` and live-applies theme/language/accent/HUD/playback/video/audio/subtitle/network/shortcuts/profiles; quick appearance/stream-quality updates persist immediately; clean `shutdown` saves config; corrupt/invalid config falls back to defaults without overwriting the file and disables that session's persistence path; window width/height saved only on clean shutdown when not fullscreen and clamped on next launch (720..3840 x 440..2160, centered); SQLite `library.db` holds queue/history/saved playlists (fallback in-memory if open fails) | Shared config save/load/validate/window-size tests in Linux CI; `validate-static.sh` checks bundle id/cask/docs consistency; macOS CI compile only (does not run all workspace tests); no GUI persistence automation | **UNVERIFIED (manual P1-4)**. Not implemented: window x/y position, maximized/mini/fullscreen/NSWindow restoration, crash-safe live volume/speed unless saved; invalid config session does not persist changes; `desktop_notifications` persists and gates the implemented `macos::notifications_native` module, and the shared `PlatformBridge::notify_track_change` macOS arm landed in PR #126 so notifications are wired in code (audit follow-up adds best-effort local artwork decode/`contentImage` attachment with metadata-only fallback; runtime delivery/permission/artwork rendering remains UNVERIFIED); `library_auto_watch` remains a no-op on macOS (shared `watch_library_folders` has no macOS watcher arm and the watcher is Linux/Windows-only), and `close_to_tray` is a no-op because shared `PlatformBridge::tray_watcher_active()` returns `false` for macOS despite the implemented `NSStatusItem` (shared UI hide-to-tray also falls through to minimize; Compass façade/Prism follow-up); the menu bar status item receives live state via the PR #126 wiring (runtime labels/update behavior remain UNVERIFIED); exact `directories` paths and cask zap paths need real-Mac confirmation |
| P1-5 | Fullscreen | `F` toggles fullscreen, `Esc` exits via `action_exit` priority context menu -> open menu -> fullscreen -> modal -> mini player -> sidebar -> stats; titlebar fullscreen button, context menu checked item, HUD/context menu, double-click video stage/titlebar drag area and command palette all call `window.toggle_fullscreen()` (`crates/lumina-ui/src/player/actions.rs`); toggling fullscreen while in mini mode exits mini first; in fullscreen client resize handles are hidden, custom titlebar/HUD remain overlays when controls are visible; viewport resize is debounced to `PlaybackCommand::ResizeViewport` for the SW renderer; fullscreen state is not persisted (shutdown skips saving size while fullscreen) | Shared keymap/exit-priority/action tests in Linux CI; macOS CI compile + headless SW playback tests only; no macOS GUI/Space/fullscreen automation | **UNVERIFIED (manual P1-5)**. Native macOS status item menu is implemented in Tiller modules (`NSStatusItem` Show/Hide/Play/Pause/Next/Previous/Quit, not a full application View menu; shared update wiring landed in PR #126, runtime unverified); native GPUI `window.toggle_fullscreen()` behavior, Spaces/fullscreen space, multi-display, titlebar/Dock/menu-bar visibility, SW frame resize/GPU path and restore-on-exit need a real Mac |
| P1-6 | Playlist | Sidebar Playlist tab (`crates/lumina-ui/src/sidebar.rs`, toggled by `L`): Open File/Folder (direct supported media only, non-recursive), Open URL, Save queue as named playlist, Import M3U, Export M3U, repeat cycle, Clear, search filter, A-Z/sort/deduplicate; row click plays index, drag grip reorder when filter empty, up/down move, remove (advancing current or stopping), current highlight; drag-drop files/dirs/playlists/subtitles/lyrics/danmaku (`crates/lumina-ui/src/player/pump.rs`); single local open adds supported siblings, multi-path/open enqueue expands explicit sources; supported types from `lumina-core/playlist.rs` (Video+Audio+CUE, M3U/M3U8 import/export with `#EXTINF`/`#EXTVLCOPT` ranges/relative paths/network URIs, external subtitle sidecars); queue + cursor persisted to SQLite `library.db` on mutations and shutdown, restored at startup without autoplay with Welcome "Last session: <title> — press Space to continue"; named saved playlists/smart playlists persisted in DB | Shared core M3U/queue/saved-playlist tests in Linux CI; `validate-static.sh` doc-type extension match; macOS CI compile + `lumina-platform` tests; no GUI playlist automation | **UNVERIFIED (manual P1-6)**. Finder/CLI `OpenPaths` routes `.m3u`/`.m3u8` files to `import_m3u_file` via `route_open_paths` (`crates/lumina-ui/src/player/pump.rs:2131-2195`), runtime unverified; folder scan is non-recursive; drag reorder disabled while filter text is non-empty; queue/saved-playlist UI, DB persistence, reorder/remove during playback and M3U export/import need real-Mac run; `library.db` persistence is skipped if the DB cannot open (in-memory fallback) |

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
| 4 | Use Finder Open With / `open -a "Lumina Player" "/path/Movie.mkv"`, then test a `.m3u` playlist and a standalone `.srt` the same way. | Media file opens in the existing app and raises/activates it; document-type lists match `Info.plist`; `.m3u` imports through `route_open_paths` and a standalone `.srt` attaches when media is active (with no active media it shows the open-media-before-subtitles hint). Record the exact behavior and whether a second instance appears. | Console/stderr/log excerpt with normalized paths, screenshots, Activity Monitor single-process check. |
| 5 | Dock-click/minimize/reopen the running app; with a second Finder/open launch while the primary is running. | Dock click/reopen raises or activates per GPUI `on_reopen` (empty-open inputs route `Raise`); second launch routes to the single primary rather than creating a second engine/socket owner. | Screenshot/recording, process list, log lines for forwarded/reopen requests. |
| 6 | IPC edge checks: with primary running launch a secondary with no paths and with `--hwdec videotoolbox` or `--software-render`; test `LUMINA_NO_IPC=1`; kill/exit primary and relaunch; inspect default vs `LUMINA_SOCKET` paths. | Secondary `--hwdec`/`--software-render` requests are rejected nonzero (even with no paths) rather than silently dropped; `LUMINA_NO_IPC=1` starts standalone; clean exit removes the socket; stale socket is cleaned only when no live listener; `--enqueue` preserved. | Terminal outputs/exit codes, socket `ls -l` before/after, logs. |
| 7 | Press Ctrl+U and open a direct URL, then use Resolve Playlist with yt-dlp present and again with it unavailable; try opening a custom `lumina://` URL via `open`. | Direct URL submits to playback or shows OSD error; resolver produces playlist items with titles/durations or shows yt-dlp-not-found/resolve-failed OSD; no custom URL scheme is registered in `Info.plist` (custom URL is not routed to the app). | Screenshots/OSD, yt-dlp version, `plutil -p "Lumina Player.app/Contents/Info.plist"`, logs. |
| 8 | Verify rendered document types from the built app bundle (`plutil -p ...Info.plist`) against the four extension groups and try one sample of each Video/Audio/Playlist/Subtitle via Finder. | Rendered Video/Audio/Playlist/Subtitle extensions and `Viewer`/`Alternate` roles match `Info.plist`; record per-type actual open behavior (M3U import and subtitle attach when media is active per `route_open_paths`). | `plutil -p` output, per-type behavior notes/screenshots. |

### P1-2 — Playback controls

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Play a video and audio file; press Space, single-click the stage, and double-click the video stage. | Space and stage single-click toggle play/pause with OSD/status/time updates; double-click toggles fullscreen without toggling playback (single-click is deferred). | Screen recording/screenshots, logs, observed OSD text. |
| 2 | Use Left/Right, Shift+Left/Right, click and drag the seek bar, and hover/click preview where available. | Position moves +/-5s / +/-30s (clamped to media/range bounds), OSD shows seek feedback, seek bar/time updates and playback resumes normally. | Short recording + timestamps/OSD, log around seek. |
| 3 | Use Up/Down volume, M mute, and the HUD volume/mute controls. | Volume changes in 5% steps clamped to 0..150 with OSD; mute toggles without losing the previous volume; audible/backend behavior matches the UI. | Screen/audio observation, OSD screenshots, logs. |
| 4 | With a multi-item queue press N/P; test P on the first item and next/previous across EOF/paused states. | N/P moves to next/previous queue item with correct highlight/title/time; P on the first item restarts it; no crash or stuck loading state. | Queue screenshot before/after, logs. |
| 5 | In Settings -> Shortcuts (or config `[keybindings]`) rebind `play_pause`/`fullscreen`/seek actions, save, restart, and try an invalid/duplicate chord. | New chords work and old defaults stop firing; invalid/duplicate drafts are rejected with a clear error and do not corrupt config; restart keeps valid bindings. | Config diff, OSD screenshot, shortcut test log. |
| 6 | With tagged media, exercise Control Center/Now Playing and hardware/media keys for play/pause/toggle/next/previous/seek/skip +/-10/30s, then stop/idle/quit. | Commands map to the active playback state (no double-fire), Now Playing title/artist/album/artwork/elapsed/rate update, and stop/idle/shutdown clears Now Playing and releases handlers. | Screenshot of Control Center, Console/log excerpt, observed media-key results. |
| 7 | Exercise titlebar/HUD/context-menu transport buttons and check for the native menu bar status item. | UI transport buttons match the shortcuts and state; the Tiller menu bar status item is present with Show/Hide, Play/Pause, Next, Previous, separator and Quit (live state wired in PR #126; runtime UNVERIFIED) and its actions dispatch commands; record appearance/behavior. | Screenshots of HUD/titlebar/context menu, menu-bar observation. |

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
| 6 | Backup `config.toml`, write invalid TOML (or make it unreadable), launch, then attempt a Settings save; also toggle `desktop_notifications`, `close_to_tray` and `library_auto_watch` in Settings. | Invalid/unreadable config falls back to defaults with a warning and does not overwrite the existing file; that session's save path is disabled/errors visibly rather than clobbering; notification/tray/watcher toggles persist in config; `desktop_notifications` gates the implemented Tiller notification module (shared `notify_track_change` wiring landed in PR #126; local artwork attaches best-effort via legacy `contentImage` with metadata-only fallback; permission/delivery/artwork rendering runtime UNVERIFIED), while close-to-tray remains a no-op (`tray_watcher_active()` is `false` on macOS despite the menu bar status item, so close still exits and hide falls through to minimize) and library auto-watch has no macOS watcher arm. Restore the config afterward. | Warning log, config checksum before/after, OSD screenshots. |

### P1-5 — Fullscreen

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Start playback, press F to enter fullscreen, then Esc to leave; repeat via titlebar fullscreen button, context-menu Fullscreen item, and double-click video stage/titlebar. | Each entry/exit path toggles fullscreen through `window.toggle_fullscreen()`; video/SW frames fill the display correctly, aspect ratio is preserved, HUD/titlebar overlays appear on pointer activity, and double-click does not toggle playback. | Screen recording/screenshots, renderer/Media Info overlay, logs. |
| 2 | In fullscreen, open the HUD/context menu/modal and press Esc first once then again; also enter mini mode and press F. | First Esc closes the highest-priority overlay (context menu -> open menu -> fullscreen -> modal -> mini -> sidebar -> stats); second Esc exits fullscreen; F from mini exits mini first and then enters fullscreen. | Key-sequence notes, screenshots, logs. |
| 3 | While fullscreen, resize/display changes, use a second display/Space, hide/show Dock/menu bar, play/seek/pause, and quit from fullscreen; relaunch. | Native macOS fullscreen/Space behavior and rendering are sane (record what GPUI actually does: own Space vs fill, menu bar/Dock visibility, display focus); resize handles are absent in fullscreen; quitting in fullscreen preserves the previous non-fullscreen window size on next launch rather than fullscreen dimensions. | Multi-display/Space screenshots, window-size/config evidence, logs. |
| 4 | Verify expected gaps: check for the native macOS menu bar status item and confirm fullscreen state restore after restart. | The Tiller menu bar status item exists (runtime UNVERIFIED; shared live-state update wiring landed in PR #126); fullscreen state is not persisted across launches (documented gaps, not regressions). | Screenshot/menu observation and restart note. |

### P1-6 — Playlist

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Press L to open the sidebar Playlist tab; use Open File, Open Folder (with nested subfolders present), Open URL, Repeat cycle, Clear. | Playlist tab shows queue/current highlight; Open Folder adds direct supported media only (non-recursive — record if nested files are absent as expected); repeat cycles Off/Repeat All/Repeat One/Shuffle; Clear stops playback and empties the queue. | Sidebar screenshots before/after, nested-folder result note, logs. |
| 2 | Drag-drop mixed files/folders/CUE/M3U/subtitles/lyrics onto the stage; add via CLI `--enqueue` and Open URL. | Supported media/dirs/CUE/M3U import with expected entries; subtitles attach only after media is loaded (or pair in a single drop), otherwise show the open-media hint; queue contains deduplicated explicit multi-path additions. | Queue screenshots, M3U/subtitle files used, logs. |
| 3 | Click a row to play, remove the current and non-current rows, drag the grip to reorder, use up/down arrows, sort A-Z, deduplicate, and reorder while a search filter is active. | Row click plays the selected queue index; drag reorder works only with empty filter (documented gap while filtering), up/down/remove mutate the queue; removing current advances to the next item or stops/reset if none; current highlight/cursor stays consistent and playback continues. | Screen recording/queue screenshots, logs. |
| 4 | Create an `.m3u` with UTF-8 BOM, comments, `#EXTINF` title/duration, relative paths, a network URI, and `#EXTVLCOPT:start-time/stop-time`; import via sidebar Import M3U, export the current queue via Export M3U, inspect and re-import the export. | Import resolves relative paths against the playlist directory, preserves titles/durations/ranges/URIs, and reports imported count; export writes a valid M3U of the queue; re-import round-trips entries. | `.m3u` contents, queue screenshots, OSD counts. |
| 5 | Build a 3-item queue, select item 2, quit cleanly; relaunch and press Space/click the Welcome "Last session" row; inspect `library.db` if needed. | Startup restores queue + cursor without autoplay, shows "Last session: <title> — press Space to continue", and Space/click starts the restored cursor item; queue mutations/shutdown persist to SQLite `library.db`; if DB open fails, log warns and in-memory fallback is used. | Welcome screenshot, queue list after restart, `sqlite3` query or log excerpt. |
| 6 | Use Save queue as a named playlist in the Playlist tab, then in Saved tab load/rename/delete/reload it after restarting the app. | Named saved playlist and items persist in the library DB, reload/rename/delete work, loading selects/plays according to the saved entries, and state survives restart. | Saved-tab screenshots, DB/config notes, logs. |
| 7 | Open an `.m3u` via Finder/CLI and attempt a playlist reorder with a non-empty filter. | `route_open_paths` imports the `.m3u` through `import_m3u_file`; drag reorder is disabled while the filter is non-empty; record actual behavior and report any difference as a defect. | Exact steps/screenshots/logs. |

### P1 acceptance evidence log (fill on a real Mac)

| Date | Build SHA | Mac model / macOS | Area (P1-1..P1-6) | Result (Pass / Fail / Blocked) | Evidence (screenshots, logs, config/DB excerpts) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| _pending (UNVERIFIED)_ | | | | | |

## P2 acceptance matrix (Item 127)

Scope: the six macOS P2 product acceptance areas for the pilot (subtitles,
library, history/playlists, theme/i18n, Mini Player, Now Playing/media-key
session). Behavior/code paths and automated/static checks below were audited
against `main` `8d85e37` without a Mac; every runtime/GUI/network/hardware
result stays **UNVERIFIED** until the owner runs the
[P2 manual verification runbook](#p2-manual-verification-runbook-owner-mac-unverified)
on real Mac hardware. No row below claims runtime acceptance. (These Item 127
P2 acceptance areas are distinct from the earlier P2 renderer/hardware-decode
roadmap slice in [Proposed next slices](#proposed-next-slices).)

| ID | Area | Actual behavior on `main` (code references) | Automated / static coverage | Runtime status and known gaps |
| :--- | :--- | :--- | :--- | :--- |
| P2-1 | Subtitles | `SubtitleConfig` defaults/validation (font, sizes, codepage, `auto_load`, `delay_step`, scale, position, colors, border, background, bold, ASS override, preferred languages, secondary style, OpenSubtitles key) at `crates/lumina-core/src/config.rs:461-622`; libmpv startup maps `sub-auto=fuzzy` (or `no`), `sub-codepage`, `sub-font*`, `sub-scale/pos/color/border-*`, `sub-back-color`, `sub-bold`, `sub-ass-override=force` (or `yes`), `secondary-sub-*` and `slang`/`alang` at `crates/lumina-backend-mpv/src/engine/mod.rs:965-1031`; live style updates via `PlaybackCommand::UpdateSubtitleStyle` (`engine/commands.rs:372-481`); external attach uses `sub-add <path> select` (`commands.rs:359-366`) from `add_external_subtitle` (`controller.rs:1418-1432`), Load External Subtitle dialog (`actions.rs:1958-1980`), drag-drop (`pump.rs:1950-2000`) and `route_open_paths` (`pump.rs:2131-2195`); HUD Subtitles menu visibility, cue seek, primary Off+tracks, secondary list excluding primary, delay +/- row, live scale/position rows, reset, encoding options, save-delay-to-file and OpenSubtitles search (`controls/menus.rs:810-1168`); track selection/mutual exclusion (`controller.rs:1343-1416`), delay clamp +/-60s (`controller.rs:1434-1452`), scale/position (`controller.rs:1454-1533`), atomic external `.srt/.vtt/.ass/.ssa` delay shift with extracted-cache refusal (`controller.rs:6171-6225`, `playlist.rs:SUBTITLE_EXTENSIONS`); Settings -> Subtitles exposes auto-load, font, preferred language, sizes, codepages, delay step, colors, border, bg opacity, scale/pos, bold, ASS override, secondary style and OpenSubtitles key (`modals/settings_subtitles.rs:20-690`); Z/X delay and Shift+G/F scale shortcuts (`keymap.rs:385-386,420-422`); online OpenSubtitles REST search/download (`core/sub_search.rs`, `modals/subtitle_search.rs:1-800`) | Shared config/subtitle/controller/UI tests in Linux CI workspace tests; pure `macos::now_playing` tests; macOS CI compile + headless SW `lumina-platform`/`lumina-backend-mpv`; `validate-static.sh` checks P2 matrix/runbook markers; no libmpv subtitle rendering, dialog, network or GUI automation | **UNVERIFIED (manual P2-1)**. Known gaps: all subtitle behavior is shared code with no macOS-specific provider; `detect_subtitle_font` probes only Linux (`fc-match`/`fc-list`) and Windows (GDI) (`crates/lumina-backend-mpv/src/engine/mod.rs:1084-1099`), so macOS passes the preferred family through unchanged (default `Noto Sans CJK SC` relies on libmpv/macOS font fallback and the installed font set; a macOS CoreText probe is a Chord-owned follow-up, G4); sidecar discovery is libmpv `sub-auto=fuzzy` only (no app-side scanner); standalone subtitle attach requires media already loaded (otherwise OSD hint); embedded subtitle extraction/transcript and OpenSubtitles network/proxy behavior need real-Mac runs |
| P2-2 | Library | Sidebar Library tab (`sidebar.rs:1872-2180`) with Add Folder native picker -> `add_library_folder_dialog` (`pump.rs:737-768`), Rescan (`pump.rs:770-830`), folder chips/remove, All/Video/Audio filter, Name/Recent/Duration sort, Items/Artists/Albums grouping (`library_groups.rs:24-520`), list/grid view (`library_grid.rs:54,1360`), search input, watched/tag filters, matched count and Load more pagination; scan uses shared `scan_library_folder` (recursive max depth 16, hidden skipped, symlink-cycle guarded, audio tags/CUE, video metadata probe worker) and `apply_library_scan` (`controller.rs:4015-4030`) syncing SQLite `library_folders`/`library_items`; playback Play/Enqueue from library rows (`sidebar.rs:1662-1850`), favorites and tag edit actions; DB opened from `database_file_path()` (`crates/lumina-app/src/main.rs:129-136`; `config.rs:187-190,249-251`) with in-memory fallback on open failure | Shared core library scan/storage/controller tests in Linux CI workspace tests; macOS CI compile + `lumina-platform` headless tests; `validate-static.sh` P2 markers; no macOS native dialog/scan/thumbnail GUI automation | **UNVERIFIED (manual P2-2)**. Known gaps: `library_auto_watch` and `watch_library_folders` are a no-op on macOS (`crates/lumina-platform/src/lib.rs:699-713`; the shared watcher is Linux/Windows-only), so only manual Add Folder/Rescan updates the library; `tray_watcher_active` also returns false on macOS, but that affects close-to-tray (see P2-5), not library updates. Background scan/video metadata probe/thumbnail cache and `rfd` folder picker need real-Mac runs; expected DB path `~/Library/Application Support/lumina-player/library.db` and fallback behavior need confirmation |
| P2-3 | History / playlists | History tab (`sidebar.rs:1413-1605`) lists SQLite `playback_history` rows from `record_play` (`storage.rs:1249-1270`) with progress/play count/filter/remove/clear and row open-source resume via `resume_playback` (`controller.rs:571-650`); `delete_history`/`clear_history` (`controller.rs:4952-4970`); position/tracks/watched state persisted by `save_position*` (`storage.rs:1275-1360`); Playlist tab (`sidebar.rs:277-670`) Open File/Folder/URL, Save queue named, Import M3U, Export M3U, repeat cycle, Clear, search filter, A-Z/Z-A/duration/reverse/deduplicate, row click plays index, drag grip reorder only when filter empty (`can_reorder = query.is_empty()`), up/down move, remove; M3U parse/format in `playlist.rs` (`parse_m3u` line 156, `format_m3u` line 471; BOM/comments/`#EXTINF`/relative paths/network URIs/`#EXTVLCOPT` ranges), dialogs `actions.rs:1861-1895`, drag-drop/`route_open_paths` (`pump.rs:1950-2000,2131-2195`); Saved tab (`sidebar.rs:1108-1410`) named playlist create/save/overwrite/rename/delete/play/add-current/remove-item plus built-in/custom smart playlists and Favorites tab (`sidebar.rs:2284-2360`); queue+cursor saved on mutations/shutdown (`controller.rs:1024-1060`) and restored at startup without autoplay (`crates/lumina-app/src/main.rs:303`), Welcome shelf (`player/welcome_shelf.rs`) and Welcome last-session line (`player/mod.rs:1070-1120,1200-1220`) | Shared core M3U/queue/saved-playlist/history SQLite tests in Linux CI; UI `route_open_paths` tests (`pump.rs` open_paths tests) in Linux CI workspace tests; macOS CI compile + `lumina-platform` headless tests; `validate-static.sh` P2 markers; no GUI/file-dialog/drag automation | **UNVERIFIED (manual P2-3)**. Known gaps: drag reorder is disabled while the queue filter is non-empty; `library.db` persistence (history, queue, playlists) is skipped with in-memory fallback if DB open fails, so nothing persists for that session; `rfd` import/export dialogs and SQLite paths need real-Mac runs; current main routes Finder/CLI `.m3u`/`.srt` via `route_open_paths` (`pump.rs:2131-2195`, tests in `pump.rs`), superseding the earlier P1-1 OpenPaths gap, but LaunchServices runtime behavior is still unverified |
| P2-4 | Theme / i18n | `AppearanceConfig` persists `language`, `theme_mode`, `accent_color`, HUD opacity/auto-hide, mini pin, visualizer, dynamic backdrop, close-to-tray and remaining-time (`crates/lumina-core/src/config.rs:859-935`); `AppThemeMode::{System,Dark,Light}` and `Language::{System,En,ZhCn}` (`config.rs:759-835`); `theme::apply_theme_mode` calls `Theme::sync_system_appearance` for System or `Theme::change(Dark/Light)` (`crates/lumina-ui/src/theme.rs:99-104`), palette adapts hover/surfaces to active dark/light (`theme.rs:49-95`); applied at view creation (`player/mod.rs:370-372`), on Settings save (`modals/settings.rs:707-710`), and the pump polls `window.appearance()` while in System mode to reapply on macOS appearance changes (`player/pump.rs:1369-1377`); Settings -> Appearance language/theme/accent/HUD controls (`settings_appearance.rs:6-280`), locale switch previews immediately in the modal and reverts/re-applies on close/save (`settings_appearance.rs:15-42`, `modals/mod.rs:795-803`, `settings.rs:626-710`), placeholders refreshed (`pump.rs:192-260`); `Key` catalog compile-time exhaustive for English and Simplified Chinese (`i18n.rs:15-67,1353-1660`) | Shared config/locale/i18n/theme tests in Linux CI workspace tests; pure macOS `now_playing` tests; macOS CI compile + headless SW tests; `validate-static.sh` P2 markers; no GUI appearance/locale automation | **UNVERIFIED (manual P2-4)**. Known gaps: `Language::System` resolves only `LC_ALL` > `LC_MESSAGES` > `LANG` (`crates/lumina-core/src/config.rs:783-801`), so a Finder/LaunchServices-launched macOS app that does not inherit shell locale env falls back to English instead of reading macOS `AppleLanguages`/`AppleLocale` (needs shared `lumina-core` change via Helm/Compass, G2); only English and Simplified Chinese locales exist; System theme following macOS dark/light and modal live language switching need real-Mac confirmation; menu bar labels use `TrayLabels`/`i18n::tray_labels` via the Tiller module (shared live-state update wiring landed in PR #126, runtime localization unverified); the shared runtime `app_id` literal remains mixed-case |
| P2-5 | Mini Player | Toggled by keybinding `toggle_mini_player` default Ctrl+M (`keymap.rs:410-411`), title-bar/context-menu buttons (`controls/title_bar.rs:328-335`, `context_menu.rs:428-434`) and command palette; `mini_player.rs` computes 420px video size with aspect-derived height clamped 180..=320 or 400x124 audio/idle (`mini_player.rs:110-127`), renders video overlay or compact audio card with drag-region `start_window_move`, pin/expand/close header (`mini_player.rs:150-235`), prev/play-pause/next, mute/volume slider/favorite, track-relative seek bar, single-click video toggles playback and double-click returns to full player (`mini_player.rs:245-251,276-775`); `enter_mini_player` (`pump.rs:615-687`) exits fullscreen first (`mini_player_entry_exits_fullscreen`), saves pre-mini size/sidebar/pin, hides sidebar/menus, resizes window, applies `mini_player_always_on_top` via shared `set_always_on_top` (macOS NSWindow level adapter), focuses and shows Mini Player OSD; `exit_mini_player` (`pump.rs:689-735`) restores pre-mini size, sidebar, pin and reloads sidebar data; fullscreen toggle/exit plans exit mini first (`actions.rs:399-405,2001-2050`); shutdown persists pre-mini size instead of compact size (`pump.rs:44-58,2030-2045`); main window min size 320x120 allows compact dimensions (`main.rs:344-346`) | Shared UI mini/action/keymap tests in Linux CI workspace tests (including `mini_window_size`, stage clicks, fullscreen-toggle exit-mini plan, shutdown window-size); pure macOS `always_on_top` tests in Linux/CI; macOS CI compile + headless SW tests; `validate-static.sh` P2 markers; no GUI/window-manager automation | **UNVERIFIED (manual P2-5)**. Known gaps: `appearance.mini_player_always_on_top` is documented as X11-only in config (`crates/lumina-core/src/config.rs:937-938`) but `enter_mini_player` calls the shared `set_always_on_top` on macOS too (NSWindow level via `always_on_top_native`), so pin/fullscreen/Spaces interaction needs real-Mac verification; `close_to_tray` is currently a no-op on macOS because shared `tray_watcher_active()` returns `false` despite the `NSStatusItem` (closing exits; shared `hide_to_tray` falls through to minimize), pending Compass façade/Prism follow-up; Mini Player restores only size, not window position; mini mode/position are not persisted across restart; native window move/resize, client decorations, multi-display restore and OSD/focus behavior need a Mac run |
| P2-6 | Now Playing / media-key session | Pure state/publisher `NowPlayingState::normalized`, `NowPlayingPublisher::decide` (track/metadata/state/rate/seek/periodic 1s/clear) and `map_remote_command` (`crates/lumina-platform/src/macos/now_playing.rs`); macOS-only `NowPlayingBridge`/`RemoteCommandRegistration`/`build_now_playing_info`/`publish_now_playing`/`clear_now_playing`/`artwork_from_path` (`now_playing_native.rs`) registers `MPRemoteCommandCenter` play, pause, togglePlayPause, nextTrack, previousTrack, changePlaybackPosition (event `positionTime`, track-scoped when track id known), skipForward/skipBackward (preferred intervals 10/30s, negative backward) with `setEnabled(true)` and RcBlock handlers sending `PlatformCommand` and returning `Success`/`CommandFailed`; publishes `MPNowPlayingInfoCenter` title/artist/album/duration/elapsed/playbackRate/artwork and sets `MPNowPlayingPlaybackState` (`Playing/Paused/Unknown/Stopped`), clears to `nowPlayingInfo=None` + `Stopped`; artwork local path regular file <=32 MiB decoded via `NSImage` best effort (`now_playing_native.rs:60-225,228-450,453-530`); `PlatformBridge` macOS fields/start/update/shutdown (`crates/lumina-platform/src/lib.rs:353-358,404-413,555-600,779-782`) feeds normalized state with `snapshot_track_identity`, metadata artist/album fallback, display duration/position, speed, monotonic `macos_epoch` and `artwork_path_for_url`, then applies idle input; UI pump calls `platform.update` each tick (`pump.rs:1610-1675`) and handles mapped `PlatformCommand`s including `track_position_relative_secs` track scoping (`pump.rs:1757-1780`); `shutdown` calls `platform.shutdown()` (`pump.rs:2048-2052`) and `PlatformBridge::Drop`/`shutdown` clears Now Playing/unregisters handlers (`lib.rs:779-800`), `NowPlayingBridge::Drop` also shuts down | Pure `macos::now_playing` publisher/mapping/seek/normalization tests in Linux/Windows/macOS CI (`cargo test -p lumina-platform --locked`), including new P2 edge-case tests; `now_playing_native` dispatch/track-slot tests compile and run only on macOS CI test target; shared `snapshot_track_identity`/`track_position_relative_secs` tests in `lumina-platform` on Linux/CI; macOS CI compile + headless SW tests; `validate-static.sh` P2 markers; no MediaPlayer/Control Center/GUI automation | **UNVERIFIED (manual P2-6)**. Known gaps: Control Center/Now Playing artwork/metadata/elapsed/rate updates, all media-key commands, track-scoped seek behavior, main-thread lifecycle and cleanup/leaks need real-Mac verification; artwork is only local cached `file://` art URL (regular file <=32 MiB), failures fall back to metadata without artwork; macOS notifications and menu bar are implemented in Tiller-owned modules (`notifications*`, `menu_bar*`; runtime UNVERIFIED; shared `notify_track_change`/`update` wiring landed in PR #126); the audit follow-up adds best-effort local artwork decode (`NSImage`, regular file <=32 MiB) attached via legacy `NSUserNotification.contentImage` (`ARTWORK_PATH_SUPPORTED = true`) with metadata-only fallback on missing/oversized/undecodable files, runtime unverified; native adapter tests are macOS-target-only and were not executed locally on Linux |

## P2 manual verification runbook (owner Mac; UNVERIFIED)

Owner-executed companion to the P2 matrix above. **Do not mark any step passed
from Linux/CI evidence:** every result here requires real Mac hardware, and
all rows start **UNVERIFIED** because the owner has no Mac. Record the build
SHA (`git rev-parse HEAD`), Mac model/macOS version, launch command/env
(`LUMINA_RENDERER`, `--hwdec`, `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR`), and
attach logs/screenshots/file excerpts as evidence. Use isolated config/data
directories when a step mutates settings, keep a sample set ready (video with
multiple audio/subtitle tracks, tagged audio with artwork, sidecar `.srt`/
`.ass`/`.vtt`, mixed media folder, `.m3u` with `#EXTINF`/relative paths), and
record any network-dependent OpenSubtitles results honestly.

### P2-1 — Subtitles

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Open media with matching sidecar subtitles (`movie.srt`, `movie.en.ass`, `movie.zh.srt`) with default `[subtitles] auto_load = true`; inspect Subtitles menu/Media Info/Transcript, then set `auto_load` off in Settings -> Subtitles, Save, and reopen the media. | When enabled libmpv `sub-auto=fuzzy` discovers/loads sibling sidecars and they appear in the track list/Media Info/Transcript; when disabled no automatic sidecar load occurs; the setting persists in `config.toml`. | Config excerpt, Subtitles menu/Media Info/Transcript screenshots, logs. |
| 2 | On media with at least two subtitle tracks, open the HUD Subtitles menu and select primary and secondary tracks; press V and Shift+V repeatedly; select the same track as secondary then as primary; toggle subtitle visibility. | Primary list shows Off plus all tracks; secondary list excludes the active primary; V cycles primary Off/tracks and Shift+V cycles secondary skipping primary; choosing the same secondary clears primary (and vice versa); visibility hides/shows subtitles; playback stays stable and OSD/Media Info match the selection. | Menu/OSD/Media Info screenshots, key-sequence notes, logs. |
| 3 | With media loaded use Subtitles -> Load External Subtitle, drag-drop `.srt`/`.ass`/`.vtt` and a corrupt/unsupported subtitle, then try dropping a standalone subtitle with no media active and a mixed media+subtitle drop/Finder open. | Dialog/drag-drop/`OpenPaths` attach an external subtitle through `sub-add <path> select` and it appears in Media Info/Transcript; corrupt/unsupported files fail gracefully without crashing (record OSD/log); no-media subtitle drop shows the open-media-before-subtitles hint; mixed media+subtitle attaches after the media loads. | Screenshots/log excerpts, dropped file names, observed OSD text. |
| 4 | During playback adjust delay with the Subtitles menu +/- row and Z/X shortcuts; check OSD/Stats overlay value. Set a non-zero delay on an external `.srt`, use Save Delay to SRT, inspect the file and reopen the media; also test an embedded/extracted subtitle if offered. | Delay changes subtitle sync live within the +/-60s clamp, OSD/Stats reflects `subtitle_delay`, and Z/X step matches `delay_step`; `sub-delay` reaches libmpv; saving shifts timestamps atomically, reloads the subtitle, resets delay to 0 and reports shifted cues; extracted-cache files are refused; delay resets for a new media load. | Subtitle file diff before/after, OSD/stats screenshot, logs. |
| 5 | Settings -> Subtitles: change font, font sizes, colors, border size/color, background opacity, scale, position, bold, override ASS, codepage, delay step, preferred subtitle languages and secondary style; Save; use live scale/position menu rows and Reset; change codepage for a non-UTF8 sidecar; restart and inspect config. | All controls persist in `config.toml` and apply live via `UpdateSubtitleStyle`; live scale/position rows update OSD and persist; font/size/colors/border/background/ASS override/secondary style visibly affect subtitles or log unsupported libmpv properties safely; codepage choice reparses/reloads cue/transcript; preferred languages map to libmpv `slang` and influence selection on new media; restart preserves settings. | Config diff, before/after subtitle screenshots, logs. |
| 6 | (Network-dependent) Open Subtitles -> Online Subtitle Search without an API key, then with an OpenSubtitles key configured; search by movie hash/filename, download/attach a result; open the Transcript sidebar, search cues and click seek. | Without a key the modal shows the set-API-key hint; with a valid key/network it returns results, downloads and attaches an external subtitle; network/proxy/DNS failures show an error without crashing; transcript lists cues for the loaded external/embedded subtitle, accounts for delay and seeks on cue click; the API key is never logged. | Modal screenshots, downloaded file path, logs (redacted), network notes. |

### P2-2 — Library

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Open Library tab -> Add Folder and pick a mixed folder with nested subfolders, hidden files and a symlink; observe the Scanning indicator, folder chip counts and OSD; then Rescan and remove the folder chip. | Native `rfd` folder picker opens; recursive scan indexes supported Video/Audio/CUE files (max depth 16, hidden skipped, symlink cycles guarded) and reports scan completion; folder chip/counts update; Rescan refreshes; remove deletes the folder and its indexed items. | Folder/tab screenshots, OSD logs, `library.db` query. |
| 2 | With `library_auto_watch = true` (default), add a new media file inside an indexed folder and wait for any automatic rescan; toggle the setting off/on in Settings -> Appearance and Save. | Current known gap: on macOS no background watcher is active (`watch_library_folders` no-op), so the library updates only after manual Rescan; toggling persists in config but shows no watcher activity. Record actual behavior. | Logs/config excerpt, before/after library counts. |
| 3 | Exercise Library filters: All/Video/Audio, Name/Recent/Duration sort, Items/Artists/Albums grouping, list/grid view, search input, watched All/Unwatched/Watched, tag filter and Load more with more items than one page. | Controls combine filters/sorts as coded; grouping renders audio artists/albums; grid thumbnails load/cache and list/grid switching is stable; Load more increases the page; matched count and empty states update; no crash or stale rows. | Tab/grid/grouping screenshots, logs. |
| 4 | From library rows/stage use Play, Enqueue (+), favorite heart and audio Edit Tags; play an item and check the queue/history/favorites/watched badges. | Play opens the selected item through the controller, Enqueue appends without starting playback, favorite/tags update and persist, history/resume behavior applies per `resume_playback`, and no duplicate backend/playlist entry appears unexpectedly. | Queue/screenshots, DB query, logs. |
| 5 | Restart the app and verify library folders/items/tags/watched/favorites persist; locate `library.db` (expected `~/Library/Application Support/lumina-player/library.db` or `LUMINA_DATA_DIR` override) and inspect it; optionally test a corrupted/read-only DB in an isolated data dir. | Rendered/library state survives restart from SQLite at the recorded path; corrupt/unopenable DB logs a warning and falls back to in-memory storage without crashing (state will not persist for that session). | `ls`/`sqlite3` output, restart screenshots, warning logs. |

### P2-3 — History / playlists

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Play several different media files, open History tab, verify progress/play-count detail and filter/search; remove one row and Clear all; quit/relaunch and confirm persistence and resume-from-row. | `playback_history` rows persist across restart, play count increments, progress reflects saved position, remove/clear persist, and clicking a row opens the source with resume behavior per `resume_playback`. | History screenshots, `sqlite3` query, logs. |
| 2 | Build a 3+ item queue, select item 2, quit cleanly; relaunch and inspect Welcome "Last session" and press Space/click it; repeat with a forced kill after changing the queue. | Clean shutdown restores queue + cursor without autoplay, shows the Welcome last-session line/shelf, and Space/click starts the restored cursor item; forced kill may lose unsaved latest mutations (record exact result); DB persistence works when `library.db` is writable. | Welcome/queue screenshots, DB query, exit method notes. |
| 3 | Open Playlist tab (L): Open File/Folder/URL, repeat cycle, Clear, queue filter, A-Z/Z-A/duration sort, reverse, deduplicate; click rows, up/down move, remove current/non-current; drag grip reorder with empty filter and while filter text is active. | Header/tools mutate queue as labeled; row click plays index; up/down/remove keep cursor/current highlight consistent (removing current advances or stops); repeat cycles Off/Repeat All/Repeat One/Shuffle; drag reorder works only with empty filter (disabled while filtering, documented gap); Clear stops/empties. | Screen recording/queue screenshots, logs. |
| 4 | Create an `.m3u` with UTF-8 BOM, comments, `#EXTINF` title/duration, relative paths, a network URI and `#EXTVLCOPT:start-time/stop-time`; Import M3U via dialog, export queue via Export M3U, inspect and re-import; also open the `.m3u` via Finder/`open -a` and CLI `lumina-player file.m3u`. | Import resolves relative paths against the playlist directory, preserves titles/durations/ranges/URIs and reports imported count; export writes a valid M3U and round-trips; Finder/CLI `.m3u` routes through `route_open_paths` -> `import_m3u_file` (not media open). | `.m3u` contents, queue screenshots, OSD counts, logs. |
| 5 | Create/save queue as a named playlist; overwrite/rename/delete, add current item, play, remove an entry; create a custom smart playlist with tag/watched/duration/folder rules; restart and verify Saved/Favorites remain. | Named saved playlists/items and smart-playlist rules persist in SQLite and reload/rename/delete/play correctly; smart playlists recompute from rules; favorites persist. | Saved-tab screenshots, DB query, restart notes. |
| 6 | Drag-drop mixed media/dirs/CUE/M3U/subtitles/lyrics/danmaku onto the stage (with and without active media). | Routing matches `pump.rs` classification: media/dirs/CUE/M3U import, subtitles attach when media active or show open-media hint, lyrics/danmaku handle per existing paths; queue deduplicates explicit multi-path additions as coded; no crash. | Queue/stage screenshots, logs, dropped file list. |

### P2-4 — Theme / i18n

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Settings -> Appearance switch theme mode Dark/Light/System and accent colors; Save and restart; while running in System mode change macOS appearance (System Settings -> Appearance dark/light). | `Theme::change`/`sync_system_appearance` applies mode/accent immediately, persists in `config.toml`, and restart restores them; in System mode the app follows macOS dark/light changes through the pump's `window.appearance()` polling without black/corrupt frames under SW renderer. | Dark/light screenshots, config diff, restart notes, logs. |
| 2 | Settings -> Appearance switch language English <-> 简体中文 <-> Follow System without saving (preview), then Cancel; repeat and Save; restart; inspect sidebar, menus, modals, OSD, context menu, command palette and shortcut labels. | Unsaved language preview reverts on close/cancel; Save persists/applies immediately and survives restart; all user-visible strings/placeholders use the catalog and render in the chosen locale without clipping/crash. | Before/after screenshots, config diff, restart evidence. |
| 3 | With config `language = "system"`, set macOS system language to Simplified Chinese (or English) and launch from Finder; then launch from a terminal with `LANG=zh_CN.UTF-8` (and with `LC_ALL` overrides). | Expected to follow the system locale; current known gap is POSIX env-only resolution, so Finder launch may stay English even on Chinese macOS while terminal `LANG=zh_CN.UTF-8` yields Chinese. Record actual results honestly as a shared-path follow-up if observed. | Finder/terminal launch screenshots, env/config excerpt. |
| 4 | Verify HUD opacity/auto-hide clamps, show-remaining-time click/persist, mini-player always-on-top switch, client titlebar/dark-light contrast and the menu bar status item. | Sliders/chips clamp to documented ranges (opacity 0.45..=0.98, auto-hide 1.0..=10.0s), settings persist, HUD time click toggles remaining/total and persists, mini pin setting persists/applies as documented, and the menu bar status item shows localized Show/Hide, Play/Pause, Next, Previous, Quit labels with shared update wiring landed in PR #126 and dispatches commands (runtime UNVERIFIED; record appearance/contrast issues). | Config diff, screenshots, menu-bar observation. |

### P2-5 — Mini Player

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | With video playing and again with audio/idle, toggle Mini Player via Ctrl+M, titlebar button, context menu and command palette. | Window resizes to compact video (420px wide, aspect-derived height clamped 180..=320) or audio/idle 400x124 layout; sidebar/menus/modals hide; Mini Player OSD appears; controls remain usable; no crash/black frame. | Screenshots, window dimensions, logs. |
| 2 | In Mini Player drag the header to move the window, toggle pin, expand/exit, close; use prev/play-pause/next, mute/volume, favorite, seek bar click/drag; single-click video stage and double-click stage. | Drag moves window; pin toggles always-on-top (`NSWindow.level` visually above another window); expand exits/restores; close follows close policy; transport/mute/volume/favorite update active playback; seek bar seeks track-relative; video single-click toggles playback and double-click returns to full player (no deferred-click double toggle); no crash. | Screen recording/screenshots, window-level observation, logs. |
| 3 | Enter Mini Player from a normal window with sidebar open/custom size/pin state, exit, then enter while fullscreen; press F in Mini Player and Esc in Mini Player; quit from Mini Player and relaunch. | Entering from fullscreen exits fullscreen first; exiting restores pre-mini size/sidebar/pin and reloads sidebar data; F from mini exits mini then toggles fullscreen; Esc exits mini per priority; shutdown in mini persists pre-mini size rather than compact size; window position is not restored (documented gap). | Before/after screenshots, config excerpt, window-size notes. |
| 4 | Record known-gap behavior: `mini_player_always_on_top` true/false on macOS (doc says X11-only but code applies shared always-on-top), launch/quit while mini, move mini across displays/Spaces, check fullscreen/Spaces interaction. | Observed behavior matches documented code/gaps (pin applies via NSWindow level on macOS; mini mode/position not persisted; move/fullscreen/multi-display behavior recorded); unexpected defects reported. | Notes/screenshots, config excerpt, logs. |

### P2-6 — Now Playing / media keys

| # | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- |
| 1 | Play tagged local audio with embedded artwork and a video; open macOS Control Center/Now Playing; inspect title/artist/album/artwork, elapsed/rate and state while playing, pausing, seeking, changing speed and switching tracks. | Control Center shows the normalized snapshot title/artist/album, duration, elapsed/rate updates (on state/rate/seek changes and ~1s periodic refresh), artwork from cached local art (regular <=32 MiB; decode/size failures log and publish metadata without artwork), and playback state Playing/Paused/Unknown/Stopped; track change updates metadata. | Control Center/Now Playing screenshots, logs, config/track notes. |
| 2 | Exercise hardware/media keys and Control Center commands for play, pause, toggle, next, previous, skip forward/backward 10/30s and position scrub; test with queue items and CUE track ranges, and change track then send a delayed position command. | Each command maps through `MPRemoteCommandCenter` to the matching `PlatformCommand` and updates app/backend exactly once (no double-fire); skip +/-10/30s; position scrub seeks track-relative, using the shared track id so a stale-track command is ignored after switching; play/pause indicators stay consistent. | Recording/notes, logs, screenshots. |
| 3 | Stop playback, reach EOF/idle, quit cleanly and force-quit; observe Control Center/Now Playing through each; check `pmset -g assertions` during play/pause/stop/quit; relaunch and test media keys again. | Stop/idle/shutdown clears `nowPlayingInfo` and sets playback state Stopped; handlers unregister on shutdown/Drop with no stale Now Playing, leaks or double-fire after relaunch; idle assertion is held while playing a loaded source and released on pause/stop/EOF/idle/shutdown (`pmset -g assertions`); relaunch re-registers commands. | Control Center screenshots, `pmset -g assertions`, logs, process notes. |
| 4 | Exercise notifications/menu bar: enable `desktop_notifications` and change tracks, check the menu bar status item, play media whose cached art is present/missing/large/corrupt, and observe main-thread/console warnings. | Tiller notification/menu bar modules are implemented and shared `notify_track_change`/`update` wiring landed in PR #126 (runtime UNVERIFIED); track changes should deliver a local notification with best-effort decoded cover art via legacy `contentImage` and clicking it should raise the window, and the status item should appear with localized labels; missing/oversized/failed artwork logs and still delivers/publishes metadata without artwork; record any crash/leak/thread warning as a defect. | Logs, screenshots, Console excerpts. |

### P2 acceptance evidence log (fill on a real Mac)

| Date | Build SHA | Mac model / macOS | Area (P2-1..P2-6) | Result (Pass / Fail / Blocked) | Evidence (screenshots, logs, config/DB excerpts) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| _pending (UNVERIFIED)_ | | | | | |

## P3 acceptance matrix (audit follow-up)

Scope: conservative macOS P3 parity mapping against `main` `8d85e37` using shared-code evidence plus the known macOS-specific gaps G4 (subtitle font probe) and G6 (HDR/EDR/GPU capability/layer path). Every runtime/GUI/GPU/network/hardware result stays **UNVERIFIED** until the owner runs the P3 manual runbook on real Mac hardware; CI compiles the workspace and runs headless software-renderer tests only, and host unit tests exercise pure policy/state, not macOS AppKit/Metal/VideoToolbox runtime. No P3 cell claims runtime acceptance.

| ID | Area | Shared-code behavior / evidence on `main` | Automated / static coverage | Runtime status and known macOS gaps |
| :--- | :--- | :--- | :--- | :--- |
| P3-1 | Advanced subtitle tools | Shared subtitle configuration/style/command paths live in `crates/lumina-core/src/config.rs`, `crates/lumina-backend-mpv/src/engine/{mod.rs,commands.rs}`, `crates/lumina-ui/src/controls/menus.rs` and `crates/lumina-ui/src/modals/settings_subtitles.rs`; `detect_subtitle_font` probes Linux (`fc-match`/`fc-list`) and Windows (GDI) only (`crates/lumina-backend-mpv/src/engine/mod.rs:1084-1099`), so macOS passes the preferred family through to libmpv; external delay save/transcript/OpenSubtitles search paths are shared | Linux CI workspace tests cover shared subtitle/style/delay/M3U/OpenSubtitles logic; macOS CI compile + headless SW `lumina-backend-mpv` tests; pure macOS tests do not cover libmpv subtitle rendering | **UNVERIFIED (P3-1)**. G4: no macOS CoreText installed-family/CJK fallback probe (Chord-owned `engine/mod.rs` follow-up); default `Noto Sans CJK SC` relies on libmpv/macOS font fallback; rendered CJK/styled ASS/live scale-position/delay-save/transcript/network behavior need a real Mac |
| P3-2 | Audio engine | Shared audio delay/10-band EQ/loudness normalization/device list and filter builders in `crates/lumina-backend-mpv/src/engine/**` and audio settings/UI in `crates/lumina-core`/`crates/lumina-ui`; libmpv owns output on macOS | Linux CI workspace tests cover filter builders, audio delay/EQ/norm composition, `RefreshAudioDevices`; macOS CI compile + headless SW tests (audio output on CI hardware not verified) | **UNVERIFIED (P3-2)**. No macOS-specific audio backend code beyond shared libmpv/SW fallback; device enumeration, live EQ/normalization audibility, delay/sync and output-device switching need a real Mac |
| P3-3 | Video transforms / crop / rotate / deinterlace | Shared video filter builders/commands/crop cycle in `crates/lumina-backend-mpv/src/engine/**` and `crates/lumina-core`/`lumina-ui`; both SW and macOS Metal renderers consume libmpv frames | Linux CI workspace and headless ffmpeg tests cover transforms/crop/flips/rotation/deinterlace/composition (skip when ffmpeg unavailable); macOS CI compile + headless SW tests | **UNVERIFIED (P3-3)**. Geometry/color parity between macOS Metal (`renderer_macos.rs`) and SW readback, rotation/crop after resize/fullscreen and GPU frame correctness need a real Mac |
| P3-4 | HDR / tone mapping / color | Shared `ToneMappingMode`/color config reaches libmpv; macOS has `renderer_macos.rs` + host-tested `render_policy.rs` with SDR fallback, HDR10/HLG negotiation, P010/VideoToolbox-copy and `CAMetalLayer` EDR metadata. G6: no caller attaches a `CAMetalLayer` to a GPUI view, so the shipping default is the internal offscreen layer with SDR/tone-mapped negotiation; `MacRenderer::capabilities()` now reports live layer/EDR-downgraded/fatal state honestly (detached/downgraded/fatal never advertise HDR/EDR output) | Host `cargo test -p lumina-platform --locked` pure `macos::render_policy` tests cover negotiation/fallback/capability honesty; Linux CI workspace tests cover shared tone-mapping settings; macOS CI compiles `renderer_macos.rs` and runs headless SW smoke with `LUMINA_RENDERER=sw`; no real-Mac GPU/EDR automation | **UNVERIFIED (P3-4)**. G6 remaining: no GPUI `CAMetalLayer` attachment (needs Chord render-thread attach/detach API + Prism/Compass GPUI Metal layer integration), no on-screen EDR/HDR10/HLG presentation or 10-bit P010 VideoToolbox-copy observation, capabilities not yet consumed by host/UI capability surfaces, and real display headroom/colorspace/tone-map quality need a Mac |
| P3-5 | GLSL shaders / mpv-only filters | Shared shader stack CRUD/presets in `lumina-core` and filter/apply/clear in `lumina-backend-mpv`; macOS libmpv receives the same options | Linux CI workspace/headless tests cover shader stack and apply/clear/missing-file warnings; macOS CI compile + headless SW tests | **UNVERIFIED (P3-5)**. Shader compilation/rendering on macOS libmpv/OpenGL/Metal path and user shader files on a real Mac need verification |
| P3-6 | Seek thumbnails | Shared lazy isolated libmpv software `ThumbnailService` with bounded cache/quantized buckets and UI previews in `lumina-core`/`lumina-backend-mpv`/`lumina-ui` | Linux CI workspace/headless tests cover thumbnail worker rendering/aspect/cache/shutdown/buckets; macOS CI compile + headless SW tests | **UNVERIFIED (P3-6)**. Thumbnail spawn/render performance, cache paths under macOS config/data dirs and hover-preview UI behavior need a real Mac |
| P3-7 | Danmaku | Shared XML/JSON parsing, lane scheduling, blocklist and overlay/UI handling in `lumina-core`/`lumina-ui` | Linux CI workspace tests cover XML/JSON/entities/GB18030/blocklist/lane scheduling; macOS CI compile only | **UNVERIFIED (P3-7)**. Danmaku file open/drag-drop, overlay timing/rendering and settings behavior need a real Mac |
| P3-8 | yt-dlp | Shared resolver/options/JSON parsing and PATH-independent helper lookup (`Contents/Helpers`, Homebrew/system paths, then `PATH`) in `lumina-core`; UI dialog/OSD errors | Linux CI workspace tests cover yt-dlp JSON/options/errors and helper lookup; macOS CI compile + headless SW tests | **UNVERIFIED (P3-8)**. Finder-launched helper discovery, network/proxy/DNS behavior, temp-config permissions and yt-dlp hook output need a real Mac |
| P3-9 | ffmpeg export | Shared export argv/filename sanitization, burn-in/style/encoding/escaping, embedded subtitle extraction, contact sheets, collision handling in `lumina-core`/`lumina-backend-mpv`/`lumina-ui`; helper binary lookup shared | Linux CI workspace tests; real-ffmpeg H.264 tests require `ffmpeg` with libx264 and skip otherwise; macOS CI compile + headless SW tests | **UNVERIFIED (P3-9)**. Finder-launched helper lookup, real ffmpeg/libx264 execution, output file permissions/dialogs and progress/cancel UI need a real Mac |
| P3-10 | Playback profiles | Shared settings-profile persistence/apply/validation in `lumina-core` and UI in `lumina-ui`; macOS `hwdec` filtering normalizes unsupported modes to `AutoSafe` | Linux CI workspace tests cover config/profile validation/clamping and capability filtering; macOS CI compile + headless SW tests | **UNVERIFIED (P3-10)**. Live profile application (video/audio/subtitle/network/hwdec), persistence across restart and interaction with macOS `VideoToolbox` capabilities need a real Mac |
| P3-11 | Sleep timer / watch stats | Shared sleep-timer countdown/extend/cancel/Pause-vs-Quit/EOF interception and watch-time accumulation/seek filtering/stats reset in `lumina-core`; macOS suspend/lock actions in Tiller modules | Linux CI workspace tests cover timer/watch-stats state; pure macOS `power` strategy/error tests; macOS CI compile + headless SW tests | **UNVERIFIED (P3-11)**. Real timer expiry/quit/Pause behavior, watch-time persistence in `library.db`, and macOS suspend/lock-screen execution (IOKit/AppleScript/login.framework consent) need a real Mac |

## P3 manual verification runbook (owner Mac; UNVERIFIED)

Conservative companion to the P3 matrix above. **Do not mark any step passed from Linux/CI evidence:** all results require real Mac hardware and remain **UNVERIFIED**. Record build SHA, Mac model/macOS version, launch command/env (`LUMINA_RENDERER=sw|metal`, `--hwdec`, `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR`), sample media, logs/screenshots, and note any observed difference as a defect.

| # | Area (ID) | Action / setup | Expected result | Evidence to record |
| :--- | :--- | :--- | :--- | :--- |
| 1 | Advanced subtitle tools (P3-1) | Load media with sidecars/multiple embedded subtitle tracks, exercise styling/delay +/-/Z/X/save-delay-to-file, scale/position, transcript cue seek and OpenSubtitles search; change preferred font family and test CJK rendering. | Shared subtitle controls apply live or report unsupported properties safely; delay/save/transcript/network paths behave as on Linux; record whether `Noto Sans CJK SC`/preferred families resolve through libmpv/macOS font fallback or render tofu (G4 gap). | Subtitle/OSD/transcript screenshots, `.srt` diff, config excerpt, logs. |
| 2 | Audio engine (P3-2) | Play audio/video, open audio devices/EQ/delay/normalization controls, adjust bands/delay and switch output device if available. | Device list populates (or shows a clean error), filters/EQ/normalization apply audibly/live, delay syncs, no crash/stall. | Audio settings screenshots, logs, Device list excerpt. |
| 3 | Video transforms/crop/rotate/deinterlace (P3-3) | Toggle rotate/flip/crop zoom/pan/aspect/deinterlace during playback and fullscreen/resize. | Video geometry/color updates correctly with correct orientation/aspect on the active renderer; no corrupt frames; SW and default Metal paths recorded separately. | Before/after screenshots, renderer/Media Info overlay, logs. |
| 4 | HDR/tone mapping/color (P3-4) | Play SDR and HDR10/HLG samples with `LUMINA_MACOS_HDR=auto|sdr|hdr10|hlg|off` on SDR and HDR displays; inspect Media Info/log negotiation, capability summary, tone-map fallback and detached/downgraded/fatal behavior. | SDR/tone-mapped output is safe with no clipped PQ/HLG by default (no attached GPUI layer); capability reporting does not claim HDR/EDR when detached/downgraded/fatal; record actual `CAMetalLayer` attachment status and whether on-screen EDR is ever active (currently expected: no GPUI layer wiring, G6). | Logs (negotiation/capabilities), display/screenshot evidence, `hwdec-current`, Media Info. |
| 5 | GLSL shaders / mpv-only filters (P3-5) | Apply/clear shader stacks/filters with valid and missing shader files. | Valid shaders/filters affect video without error; missing files warn cleanly; playback remains stable; SW fallback safely warns/handles unsupported filters. | Shader config excerpt, before/after screenshots, logs. |
| 6 | Seek thumbnails (P3-6) | Hover/seek over video timeline and scrub; observe thumbnail previews and cache under macOS config/data dirs. | Thumbnails render asynchronously with correct aspect/timestamps, cache is bounded, no UI stall or stale previews on seek/EOF. | Preview screenshots, cache directory listing, logs. |
| 7 | Danmaku (P3-7) | Load XML/JSON danmaku media/files, toggle display, test blocklist/lane overlap and malformed files. | Valid danmaku overlays schedule/scroll without overlap; blocklist applies; malformed files fail gracefully without crash. | Overlay screenshot, file excerpt, logs. |
| 8 | yt-dlp (P3-8) | With yt-dlp unavailable, on PATH and via helper lookup, open/resolve a URL; test a failing/offline URL. | Resolver returns playlist items or a clear yt-dlp-not-found/failure OSD; no hang/crash; helper discovery works for a Finder-launched bundle where applicable. | Dialog/queue screenshots, yt-dlp version, logs. |
| 9 | ffmpeg export (P3-9) | Export mp4/GIF/WebP clips/contact sheets and embedded subtitle extraction with ffmpeg available/unavailable; test cancel/collision. | Export writes valid output atomically/progresses/cancels cleanly; missing ffmpeg shows clear hint; output names/collisions follow shared rules. | Output files, dialog/progress screenshots, logs. |
| 10 | Playback profiles (P3-10) | Create/save/apply/delete playback profiles across video/audio/subtitle/network settings and unsupported persisted `hwdec` values; restart. | Profiles persist/apply live and survive restart; unsupported `hwdec` values normalize to `AutoSafe` and playback remains stable. | Config diff, settings screenshots, restart notes. |
| 11 | Sleep timer / watch stats (P3-11) | Arm sleep timer during playback with pause/quit/EOF extension/cancel variants; play/seek several items and inspect watch stats; if testing sleep/lock, use suspend/lock actions on a disposable session. | Timer intercepts EOF/pauses or quits per configured behavior, watch stats accumulate/reset per shared rules, and macOS suspend/lock actions either work or report clean `PlatformError`/consent errors without crash. | Timer/stats screenshots, `library.db` query, `pmset -g assertions`/logs. |

### P3 acceptance evidence log (fill on a real Mac)

| Date | Build SHA | Mac model / macOS | Area (P3-1..P3-11) | Result (Pass / Fail / Blocked) | Evidence (screenshots, logs, config/DB excerpts) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| _pending (UNVERIFIED)_ | | | | | |

## Known code-level follow-ups from the macOS parity audit (2026-12-19)

Statuses are code/compile facts only; real-Mac runtime remains **UNVERIFIED** for all of them.

- **G1 library auto-watch (Compass):** `PlatformBridge::watch_library_folders` has no macOS arm and the shared watcher is Linux/Windows-only, so `library_auto_watch` is a no-op on macOS. Needs a Tiller-owned macOS watcher module plus Compass façade/Cargo target-dep wiring (`notify`/`parking_lot` are existing workspace deps).
- **G2 system locale (Compass):** `Language::System` resolves POSIX env vars only on macOS; Finder launches fall back to English instead of `AppleLanguages`/`AppleLocale`. Needs a shared `lumina-core` change.
- **G3 close-to-tray (Compass + optional Prism):** the menu bar `NSStatusItem` exists, but shared `PlatformBridge::tray_watcher_active()` returns `false` on macOS, so `close_to_tray` still exits and shared UI hide-to-tray falls through to minimize. Needs the macOS façade arm (and optionally Prism true hide/restore semantics).
- **G4 subtitle font probe (Chord):** no macOS CoreText family/CJK fallback probe in `engine/mod.rs`; preferred family passes through unchanged to libmpv.
- **G5 notification artwork (addressed in Tiller-owned files):** best-effort local decode (`NSImage`, regular file <=32 MiB) attaches legacy `NSUserNotification.contentImage` (`ARTWORK_PATH_SUPPORTED = true`); failures deliver metadata only. Runtime artwork rendering/delivery/permission remain **UNVERIFIED**.
- **G6 renderer capability honesty (slice 1 addressed in Tiller-owned files):** `MacRenderer::capabilities()` reports live attached/downgraded/fatal state via pure `runtime_capability_report`; detached/downgraded/fatal never advertise HDR/EDR output. Remaining integration: Chord render-thread attach/detach + capability query API, Prism/Compass GPUI `CAMetalLayer`/EDR presentation, host/UI capability consumption and persisted HDR preference; runtime **UNVERIFIED**.

## macOS verification checklist

Owner box-ticking list for level (c) above and the P4 manual sign-off. **All
items below are runtime checks that remain unverified** and require owner Mac
hardware (plus owner signing credentials where noted). The detailed P1-1..P1-6
and P2-1..P2-6 steps, expected results and evidence fields live in the
[P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified)
and [P2 manual verification runbook](#p2-manual-verification-runbook-owner-mac-unverified)
above, plus the [P3 acceptance matrix](#p3-acceptance-matrix-audit-follow-up)
and [P3 manual verification runbook](#p3-manual-verification-runbook-owner-mac-unverified)
for shared-code P3 features; the
[P1 acceptance evidence log](#p1-acceptance-evidence-log-fill-on-a-real-mac)
and [P2 acceptance evidence log](#p2-acceptance-evidence-log-fill-on-a-real-mac)
remain pending.

> **Current verification limitation:** the owner has no Mac available right
> now. macOS runtime/GPU/media-key/Apple Events/signing/Gatekeeper verification
> and throwaway Mac prototypes are deferred until a Mac is available. CI covers
> compile + headless SW tests only (`.github/workflows/cross-platform.yml`
> macOS job as extended by PR #32 / merge `6b12114`; latest recorded passing
> run at `main` `8d85e37`, `Cross-platform compile` run 50480398033), and CI
> does not validate GPU/Metal/VideoToolbox hardware behavior, notification
> artwork rendering or interactive P1/P2/P3 flows.
>
> **M2 decision (baseline retained; Item 37 adds the Metal/EDR path):** keep
> SW + VideoToolbox-copy as the shipping macOS baseline/fallback. Item 37
> implements the Tiller-owned macOS GPU/HDR module
> (`renderer_macos.rs` + pure `render_policy.rs`) with OpenGL/IOSurface ->
> Metal EDR presentation, with shared wiring landed via Chord in PR #139 and
> real-Mac validation pending; true zero-copy (libmpv `CVPixelBuffer` -> `gpui::surface()`) and
> GPUI fork/4K60 work remain deferred. Real-Mac runtime behavior for the new
> renderer stays **UNVERIFIED**.

- **Item 60** (Compass macOS dispatch wiring, PR #30) is **merged on `main`**
  (`cdd62c3`); runtime checks below still await a Mac.
- **Item 61** (Compass UI capability filtering and the agreed fallback for
  unsupported persisted `hwdec` modes, PR #46) is **merged on `main`**
  (`0159ea1`).
- **Item 104 / PR #71** packaging and unsigned release skeleton is **merged on
  `main`** (`10bbbdb`); **Item 116** adds the P1 acceptance matrix/runbook,
  lowercase macOS bundle id and static consistency checks in this refresh.
- **Item 37** added the Tiller-owned macOS GPU/HDR renderer implementation
  (`crates/lumina-backend-mpv/src/renderer_macos.rs`) and host-tested policy
  (`crates/lumina-platform/src/macos/render_policy.rs`); shared Chord wiring
  (module declaration, target dependency, `RendererKind::Metal` arms) landed
  in PR #139 and the native module compiles on macOS CI. Real-Mac
  HDR/EDR/Metal/VideoToolbox runtime is **UNVERIFIED**.
- **Planned / deferred** marks work with no implementation on `main` yet
  (packaging/signing runtime; GPUI EDR layer integration and true zero-copy);
  menu bar, notifications and native power actions are implemented in
  Tiller-owned modules and wired via PR #126 (runtime UNVERIFIED).

`HwDecMode::VideoToolbox` (`videotoolbox-copy` in libmpv), the static
`PlaybackBackend::hwdec_capabilities()` query and the Item 61 UI
capability-filtering wiring are on `main`; the headless SW tests run on macOS
CI, but every interactive/hardware macOS runtime result below remains pending.

### M1 — hardware decode and renderer runtime (owner Mac; UNVERIFIED)

- [ ] Build and launch the macOS app (GUI) with Item 60 dispatch wiring on
  `main`; confirm that the default launch (no env override) selects the wired
  `MacRenderer`/Metal path when setup succeeds and falls back to Software (`SW`)
  on setup failure, while `LUMINA_RENDERER=sw` forces Software, with correct
  video frames/playback on both paths. Record the renderer shown in Media Info
  and the `I` diagnostics overlay. Both paths remain runtime **UNVERIFIED** on
  real Mac hardware; headless SW playback is exercised by the macOS CI job,
  but interactive GUI/launch behavior is not.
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
- [ ] **[Item 37, runtime UNVERIFIED] macOS Metal/EDR renderer:** with the
  PR #139 shared wiring landed and on a real Mac, verify `renderer_macos.rs`
  compiles/links (OpenGL/IOSurface/Metal/QuartzCore frameworks; macOS CI
  compiles the module), falls back to `SwRenderer` when Metal/CGL setup fails,
  and `LUMINA_RENDERER=sw` still forces software. Verify `LUMINA_MACOS_HDR=auto|sdr|hdr10|hlg|off` selects the
  expected negotiation/log output, `hwdec=videotoolbox-copy` reports P010/
  10-bit decode and `hwdec-current`, SDR/HDR10/HLG output appears correctly on
  SDR and HDR displays (EDR metadata/colorspace), the `NSScreen` EDR/headroom
  probe behaves on SDR/HDR/multi-display setups, tone-map fallback works when
  EDR is unavailable or detached, post-setup failures downgrade to SDR or
  enter fatal state without per-frame loops, `MacRenderer::capabilities()`
  reports detached/downgraded/fatal state honestly (no HDR/EDR until an EDR
  layer is attached and healthy; fatal falls back to software baseline),
  attaching and detaching a layer never dereferences a released pointer,
  `setFramebufferOnly:NO` blit presentation has no black/corrupt frames or
  leaks, resize/fullscreen/occlusion behaves, and readback BGRA8 frames match
  the SW renderer. Record evidence in the manual evidence log; until then all
  of this is UNVERIFIED.
- [ ] **[Deferred] GPUI EDR layer + true zero-copy:** attaching the Metal EDR
  layer to the GPUI canvas and true zero-copy (`CVPixelBuffer` ->
  `gpui::surface()`) remain deferred and require Compass/Prism contract and
  UI changes; 4K60 remains a later owner decision. CGL/OpenGL FBO + PBO
  prototype work is superseded by the Item 37 Metal/EDR implementation for
  planning, but real-Mac performance/behavior is still unverified.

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
  `LUMINA_NO_IPC=1`, socket override/cleanup, Ctrl+U URL/resolve dialog;
  verify playlist/subtitle `OpenPaths` routing (`route_open_paths`) and note
  the absence of a custom URL scheme.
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
  persistence; notification/tray/watcher toggles - shared wiring landed in
  PR #126, notification local artwork attachment added in the audit follow-up
  and runtime delivery/artwork rendering is UNVERIFIED; close-to-tray is a
  no-op because `tray_watcher_active()` is false on macOS despite the status
  item, and library auto-watch has no macOS watcher arm).
- [ ] **P1-5 Fullscreen:** F/Esc, titlebar/context menu/command palette/
  double-click paths, Esc overlay priority, mini-player interaction, native
  fullscreen/Spaces/multi-display rendering and restore; confirm the menu bar
  status item behavior (runtime UNVERIFIED) and no fullscreen-state
  persistence.
- [ ] **P1-6 Playlist:** sidebar Open File/Folder/URL, add/remove/reorder/
  select/play, drag-drop and file-type handling, M3U import/export round-trip,
  queue+cursor persistence via `library.db`/Welcome last-session, named saved
  playlists; record the known non-recursive folder scan, filter-disabled drag
  reorder and Finder M3U-open gaps.

### P2 — acceptance areas (owner Mac; UNVERIFIED)

Detailed steps, expected results and evidence fields are in the
[P2 manual verification runbook](#p2-manual-verification-runbook-owner-mac-unverified);
tick an item only after completing its runbook rows on real Mac hardware and
recording the evidence in the [P2 acceptance evidence log](#p2-acceptance-evidence-log-fill-on-a-real-mac).

- [ ] **P2-1 Subtitles:** sidecar discovery with `auto_load` on/off, embedded/
  external track selection + bilingual mutual exclusion, Load External
  Subtitle/drag-drop/`OpenPaths` attach (including corrupt/no-media cases),
  delay +/-/Z/X and save-to-file, Settings styling/codepage/preferred
  languages persistence, OpenSubtitles search/download and Transcript behavior.
- [ ] **P2-2 Library:** Add Folder/Rescan/remove, recursive scan depth/hidden/
  symlink behavior, filters/sort/grouping/list-grid/search/Load more,
  play/enqueue/favorite/tag actions, SQLite persistence + path + corrupt-DB
  fallback; record `library_auto_watch` remaining a no-op on macOS and
  `tray_watcher_active()` affecting close-to-tray, not library updates.
- [ ] **P2-3 History / playlists:** history persistence/progress/play count/
  remove/clear/resume; queue+cursor clean restart and Welcome last-session;
  Playlist tab actions/reorder/filter gap; M3U import/export round-trip plus
  Finder/CLI routing; saved/custom smart playlists/favorites persistence;
  drag-drop routing.
- [ ] **P2-4 Theme / i18n:** Dark/Light/System persistence and live macOS
  appearance following, accent/HUD clamps, English/简体中文 live preview/
  cancel/save/restart, Follow System locale behavior from Finder vs terminal
  (record POSIX-env-only gap and missing `AppleLanguages`/`AppleLocale` probe),
  client titlebar contrast and menu bar status item localization (runtime
  UNVERIFIED).
- [ ] **P2-5 Mini Player:** Ctrl+M/titlebar/context-menu/palette entry, compact
  video/audio sizes and controls, drag/pin/expand/close/transport/volume/
  favorite/seek/single-double-click behavior, fullscreen enter/exit and F/Esc
  plans, restore of pre-mini size/sidebar/pin, shutdown size persistence;
  record pin-doc mismatch, position/restart persistence and multi-display
  gaps.
- [ ] **P2-6 Now Playing / media keys:** Control Center metadata/artwork/
  elapsed/rate/state updates, all media-key/control commands including
  skip +/-10/30s and track-scoped position seek with stale-track guard,
  stop/EOF/idle/shutdown clear + handler unregister + idle assertion release,
  relaunch re-registration; record artwork fallback (Now Playing and legacy
  notification `contentImage` best-effort attachment) and any notification/
  menu-bar behavior (runtime UNVERIFIED).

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
  behavior is recorded, and launch flags are not forwarded. Current `main`
  routes Finder/CLI `.m3u`/`.m3u8` opens through `route_open_paths` to M3U
  import and attaches standalone subtitles only when media is active
  (otherwise the open-media-before-subtitles OSD hint); verify the actual
  LaunchServices behavior on a real bundle.
- [ ] **Single instance / IPC:** from a terminal, `lumina-player <file>`
  forwards to the running primary over the Unix socket (`LUMINA_SOCKET`
  override and default per-UID temp-dir socket), `--enqueue` appends, secondary
  `--hwdec`/`--software-render` are rejected, `LUMINA_NO_IPC=1` runs standalone,
  and stale-socket/graceful-exit cleanup works.
- [ ] **[Item 60, merged PR #30] Single instance / LaunchServices:** a second
  Finder/`open` launch routes the Apple Event to the existing instance rather
  than spawning an unsafe second owner; reopen/dock-click raises the window as
  agreed (GPUI `on_reopen` sends `Raise` when no visible windows exist).
- [ ] **Menu bar (`NSStatusItem`, Item 17 Tiller module; wired in PR #126;
  runtime UNVERIFIED):** verify the startup-created status item's Show/Hide,
  Play/Pause, Next, Previous, Quit actions, localized labels with shared
  `update` wiring landed in PR #126, template icon in light/dark menu bars,
  main-thread update marshalling, removal on quit, and the agreed dock-icon
  activation policy (regular app for the pilot).
- [ ] **Notifications (Item 17 Tiller module; wired in PR #126; runtime
  UNVERIFIED):** confirm startup requests no notification permission prompt;
  with shared `notify_track_change` wiring landed in PR #126 and
  `desktop_notifications` enabled, verify track-change payload/delivery,
  consecutive-duplicate suppression, local cover-artwork decode/`contentImage`
  attachment and metadata-only fallback (missing/large/corrupt art),
  click-to-Raise, and permission denial behavior with a signed bundle
  identity; record legacy `NSUserNotification` behavior on current macOS.
- [ ] **Power actions (Item 17 Tiller modules; wired in PR #126; runtime
  UNVERIFIED):** with shared `power.rs` delegation landed in PR #126, verify
  suspend, lock screen and the extra macOS shutdown equivalent on real
  hardware; confirm clean non-fatal `PlatformError::Other` reporting when
  IOKit/`login.framework` symbols are unavailable or AppleScript Automation is
  denied, and check actual sleep/lock/shutdown behavior and private/legacy API
  implications.
- [ ] **Idle inhibition / power assertion:** already implemented on `main`
  (`IOPMAssertionCreateWithName("PreventUserIdleDisplaySleep")` during loaded
  playback, released on pause/stop/EOF/idle/shutdown/`Drop`); verify held and
  released assertions with `pmset -g assertions` on a real Mac.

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
5. **HDR / 4K60 later decision:** Item 37 implements the macOS Metal/EDR
   renderer (`renderer_macos.rs` + pure `render_policy.rs`) with
   VideoToolbox-copy 10-bit decode negotiation, PQ/HLG output and SDR
   tone-map fallback; shared wiring landed in PR #139, while real-Mac
   validation remains pending and all runtime behavior remains UNVERIFIED. Whether/when to pursue true
   zero-copy, GPUI EDR layer wiring, 4K60 or a GPUI fork remains a later owner
   decision.
6. **Notifications:** Item 17 implements lazy track notifications with legacy
   `NSUserNotificationCenter` (no new dependency; shared wiring landed in PR
   #126); the audit follow-up attaches best-effort decoded local artwork via
   legacy `NSUserNotification.contentImage` (`NSImage`, metadata-only
   fallback). Decide whether to migrate to `UNUserNotificationCenter` by
   adding `objc2-user-notifications` after signed bundle identity, permission
   prompt UX and artwork rendering on current macOS are verified/approved.
7. **Homebrew cask/tap ownership:** tap repository name/ownership (for example
   `ethanffu/tap`) and who updates casks on release; publishing waits until
   after the first signed-and-notarized DMG, and cask/tap publication (including
   any workflow automation) needs separate owner approval.
8. **Release libmpv pin:** which exact pinned libmpv build and non-system
   codec dylib set to redistribute in `Contents/Frameworks` (and how to handle
   LGPL/GPL notices/source information) still needs selection/verification.
9. **Menu bar / power-action UX:** activation policy for the menu bar (regular
   app for the pilot, accessory later only with owner UX approval) and
   native suspend/lock-screen API choices (`IOPMSleepSystem` with AppleScript
   fallback vs alternative; `SACLockScreenImmediate` vs alternative) after
   real-Mac investigation, including private/legacy API and AppleScript
   Automation consent implications for signed distribution.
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
  `mpv`/`ffmpeg` + headless SW tests (PR #32, `6b12114`) are merged; `main`
  `8d85e37` passed all workflows (`Cross-platform compile` run 50480398033,
  `CI` run 50480398042, `OHOS` run 50480398134, `Quality gates` run
  50480398047). Owner-approved defaults are min macOS `13.0` and arm64-first
  pilot.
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
  Item 17 shared wiring (menu bar live `update` call, notification
  `notify_track_change`/`shutdown` arms and `power.rs` delegation) landed via
  Compass in PR #126, so verify menu bar, notifications and power actions on a
  Mac; optionally route `.m3u`/subtitle
  document opens through shared request-sharing wiring.
- **P2 — renderer and hardware decode (roadmap slice; distinct from the Item
  127 P2 acceptance matrix/runbook above):** `HwDecMode::VideoToolbox`, static
  capability reporting (PR #23) and UI/controller/config/snapshot capability
  filtering (PR #46) are merged. Item 37 added `renderer_macos.rs` (OpenGL FBO
  + IOSurface -> Metal EDR, `videotoolbox-copy` 10-bit negotiation, HDR10/HLG
  and SDR tone-map fallback) and pure `render_policy.rs` host tests; the
  Chord-owned shared wiring (module declaration, target dependency,
  `RendererKind::Metal`/`create_renderer` hook) landed in PR #139 and PR #141
  updated the headless smoke expectation, so cargo/macOS CI compile
  `renderer_macos.rs`. The audit follow-up made `MacRenderer::capabilities()`
  report live layer/downgrade/fatal state honestly. Remaining: run the
  real-Mac HDR/EDR/VideoToolbox verification checklist, attach a UI
  `CAMetalLayer` for on-screen EDR when approved (Chord render-thread
  attach/detach API + Prism/Compass GPUI Metal layer integration), and keep
  true zero-copy/4K60/GPUI forks as later owner decisions.
- **P3 — bundle, sign and release (packaging; distinct from the P3 shared
  feature acceptance matrix/runbook above):** packaging skeleton and unsigned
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
  artwork rendering/legacy-vs-modern notification UX, power-action UX,
  macOS-specific window chrome/fullscreen/Spaces behavior, and owner manual
  P1/P2/P3 runbook/checklist sign-off once a Mac is available
  ([P1 manual verification runbook](#p1-manual-verification-runbook-owner-mac-unverified),
  [P2 manual verification runbook](#p2-manual-verification-runbook-owner-mac-unverified),
  [P3 manual verification runbook](#p3-manual-verification-runbook-owner-mac-unverified)
  and [macOS verification checklist](#macos-verification-checklist)).

## References

- `crates/lumina-platform/src/lib.rs` — `PlatformBridge` (including macOS
  fields/start/update/shutdown and always-on-top wrapper), `PlatformCommand`,
  `PlatformError`, Linux-only module gates and remaining non-Linux stubs.
- `crates/lumina-platform/src/macos/` — pure decision modules
  (`now_playing.rs`, `idle_inhibit.rs`, `always_on_top.rs`, `open_file.rs`,
  `menu_bar.rs`, `notifications.rs`, `power.rs`, `render_policy.rs`), native
  adapters (`*_native.rs`, including `menu_bar_native.rs`,
  `notifications_native.rs`, `power_native.rs`) and `README.md`.
- `crates/lumina-backend-mpv/src/renderer_macos.rs` — Item 37 macOS
  VideoToolbox-copy + IOSurface/Metal EDR renderer (wired in PR #139 and
  compiled by macOS CI; real-Mac runtime UNVERIFIED).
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
  gating, software fallback and `platform_hwdec_capabilities()`; shared
  `renderer_macos` module declaration/dependency/`RendererKind::Metal` wiring
  landed via Chord in PR #139 (real-Mac runtime UNVERIFIED).
- `crates/lumina-app/src/main.rs`, `Cargo.toml`,
  `crates/lumina-app/src/macos.rs` — startup wiring, IPC and GPUI
  open/reopen hooks.
- `.github/workflows/cross-platform.yml` — Windows compile check, macOS
  compile + headless SW tests, Windows platform tests.
- `.github/workflows/release-macos.yml` — manually dispatched unsigned macOS
  packaging skeleton (SHA-pinned actions; no secrets/signing/release publication).
- `docs/ARCHITECTURE.md`, `docs/OWNERSHIP.md`, `docs/TESTING.md`,
  `docs/PACKAGING.md`.
- P2 acceptance/runbook (Item 127) — `crates/lumina-ui/src/**`
  (`sidebar.rs`, `library_grid.rs`, `library_groups.rs`, `mini_player.rs`,
  `player/pump.rs`, `player/actions.rs`, `theme.rs`, `i18n.rs`,
  `controls/menus.rs`, `modals/settings_*.rs`), `crates/lumina-core/src/**`
  (`config.rs`, `library.rs`, `storage.rs`, `playlist.rs`, `subtitles.rs`,
  `sub_search.rs`, `state/controller.rs`), `crates/lumina-backend-mpv/src/**`
  (`engine/mod.rs`, `engine/commands.rs`).
- `packaging/macos/README.md`, `packaging/macos/Info.plist`,
  `packaging/macos/entitlements.plist`, `packaging/macos/render-homebrew-cask.sh`,
  `packaging/macos/validate-static.sh`,
  `packaging/macos/homebrew/lumina-player.rb.template`,
  `assets/macos/README.md`.
