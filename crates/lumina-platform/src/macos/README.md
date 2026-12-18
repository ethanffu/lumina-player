# macOS pure-Rust platform modules (P0/P1)

This directory contains the self-contained, pure-Rust decision/mapping layer for
macOS platform integration. It uses only `std` (no `crate::` imports, no
Objective-C/AppKit/IOKit/MediaPlayer FFI) so it compiles and is unit-tested on
Linux before Compass wires native adapters and target dependencies into
`lumina-platform`.

## Module API overview

| Module | Purpose | Key API |
| :--- | :--- | :--- |
| `now_playing.rs` | Now Playing metadata/state normalization, republish/clear decisions, remote-command mapping | `NowPlayingState::normalized`, `NowPlayingPublisher::decide` -> `NowPlayingAction`, `is_seek_jump`, `map_remote_command` -> `AppCommandIntent`, `relative_secs_to_micros`, `position_secs_to_micros` |
| `idle_inhibit.rs` | Idempotent `IOPMAssertion` lifecycle state machine with failure/retry handling | `IdleInhibitInput`, `IdleInhibitorState::decide` -> `IdleInhibitAction`, `on_acquire_result`, `retry`, `shutdown`, `status` |
| `always_on_top.rs` | Idempotent `NSWindow.level` decision and shared-outcome equivalent | `WindowLevel`, `WindowAvailability`, `AlwaysOnTopState::request` -> `AlwaysOnTopDecision { action, outcome }`, `mark_apply_failed`, `window_replaced` |
| `open_file.rs` | Ordered/deduplicated open-input normalization (paths + safe local `file://` URLs), primary/secondary routing, launch-flag rejection | `normalize_open_inputs`, `normalize_open_input`, `LaunchFlags::rejection_reason`, `route_open_inputs` -> `OpenRouteOutcome` / `OpenIntent` |

### Adapter contracts (summary)

- **Now Playing** (`now_playing.rs`): map `PlayerSnapshot`/tags into
  `NowPlayingState::normalized` using `snapshot_track_identity(snapshot)` for
  `track_id`, pass a monotonic `now_ms` to `NowPlayingPublisher::decide`, and
  apply `Publish`/`Clear`/`None` to `MPNowPlayingInfoCenter.default()`.
  `map_remote_command` returns `AppCommandIntent` values that Compass's adapter
  sends as the matching `PlatformCommand` variants
  (`Play`, `Pause`, `TogglePlayPause`, `Next`, `Previous`,
  `SeekRelativeMicros`, `SetPositionMicros`, `SetPositionForTrackMicros`).
  Track-scoped positions use `SetPositionForTrackMicros` when a track id is
  known; the UI resolves it with `track_position_relative_secs`.
- **Idle inhibit** (`idle_inhibit.rs`): compute `IdleInhibitInput` from
  `PlaybackStatus`/source/feature flag; on `Acquire` call
  `IOPMAssertionCreateWithName` and report success/failure with
  `on_acquire_result`; on `Release` call `IOPMAssertionRelease` and clear the
  stored `IOPMAssertionID`; call `shutdown` from `PlatformBridge::shutdown`/`Drop`.
- **Always-on-top** (`always_on_top.rs`): map the GPUI window's
  `RawWindowHandle::AppKit`/`NSWindow` to `WindowAvailability`, lock the state,
  call `request`, apply `SetLevel(Floating)` -> `NSFloatingWindowLevel` /
  `SetLevel(Normal)` -> `NSNormalWindowLevel`, convert the local outcome to
  shared `lumina_platform::AlwaysOnTopOutcome` (`Applied`/`Unsupported`), call
  `mark_apply_failed` on AppKit failure, and `window_replaced` on window
  recreation. Keep the shared `AlwaysOnTopOutcome` enum unchanged (the UI still
  matches `WaylandCompositorManaged`).
- **Open file** (`open_file.rs`): feed Apple Event paths/`NSURL`s or CLI
  arguments to `route_open_inputs`; translate `OpenIntent::OpenPaths` ->
  `PlatformCommand::OpenPaths { paths, enqueue }` and `OpenIntent::Raise` ->
  `PlatformCommand::Raise`; surface `OpenRouteOutcome::Rejected` instead of
  forwarding `--hwdec`/`--software-render` to an existing instance.

## Linux standalone test command

The modules can be compiled/tested without `lib.rs`/Cargo wiring on Linux:

```bash
tmp_dir="$(mktemp -d)"
cat > "$tmp_dir/macos_platform_harness.rs" <<EOF
#[path = "$PWD/crates/lumina-platform/src/macos/mod.rs"]
mod macos;
EOF
rustc --edition 2021 --test "$tmp_dir/macos_platform_harness.rs" \
    -o "$tmp_dir/macos_platform_harness"
"$tmp_dir/macos_platform_harness"
rm -rf "$tmp_dir"
```

Formatting check:

```bash
rustfmt --edition 2021 --check \
  crates/lumina-platform/src/macos/mod.rs \
  crates/lumina-platform/src/macos/now_playing.rs \
  crates/lumina-platform/src/macos/idle_inhibit.rs \
  crates/lumina-platform/src/macos/always_on_top.rs \
  crates/lumina-platform/src/macos/open_file.rs
```

## Requested Compass wiring and dependency list

Everything below is a **request** to Compass (shared paths are Compass-owned);
nothing outside `crates/lumina-platform/src/macos/**` is changed by this task.
New dependencies are marked **requested, not added**.

### 1. `crates/lumina-platform/src/lib.rs` changes

- **Module declaration / test gating**: add
  ```rust
  #[cfg(any(target_os = "macos", test))]
  pub mod macos;
  ```
  This lets Linux `cargo test -p lumina-platform` (and `cargo check
  --workspace --all-targets` test targets) compile and run the inline pure
  module tests while keeping the module absent from non-macOS non-test
  libraries. If integration tests under `crates/lumina-platform/tests/` should
  import the pure API, use unconditional `pub mod macos;` instead (do not gate
  with `#[cfg(target_os = "macos")]` alone, which would skip Linux unit tests).
  Keep native adapter submodules gated with `#[cfg(target_os = "macos")]` inside
  `macos/mod.rs` once they are added.
- **Time import**: widen
  `use std::time::{Duration, Instant};` to
  `#[cfg(any(all(target_os = "linux", not(target_env = "ohos")), target_os = "macos"))]`
  for the macOS now-playing monotonic clock/idle-inhibit wiring.
- **`PlatformBridge` fields**: add macOS-gated fields alongside the Linux ones,
  for example:
  ```rust
  #[cfg(target_os = "macos")]
  macos_now_playing: Option<macos::now_playing::NowPlayingPublisher>,
  #[cfg(target_os = "macos")]
  macos_now_playing_epoch: Instant,
  #[cfg(target_os = "macos")]
  macos_idle_inhibitor: Option<macos::idle_inhibit::IdleInhibitorState>,
  #[cfg(target_os = "macos")]
  macos_idle_assertion_id: Option<u32>, // IOPMAssertionID, adapter-owned
  #[cfg(target_os = "macos")]
  macos_native: Option<MacPlatformAdapter>, // adapter-owned MPRemoteCommandCenter targets/status item state
  ```
  Keep the Linux-gated fields unchanged and add the equivalent adapter-owned
  native handles (`MPRemoteCommandCenter` target tokens, `NSStatusItem`, latest
  track id shared with remote-seek handlers, etc.) once the native adapter
  module lands. `AlwaysOnTopState` can live in a module-level
  `Mutex<AlwaysOnTopState>` used by the free `set_always_on_top` function.
- **`PlatformBridge::start_with_channel`**: add a dedicated
  `#[cfg(target_os = "macos")]` initialization arm (and narrow the current
  non-Linux fallback to exclude macOS):
  - construct `NowPlayingPublisher::new()`, `IdleInhibitorState::new()`,
    `Instant::now()` epoch, and native adapter state;
  - register `MPRemoteCommandCenter` handlers (play, pause, toggle, next,
    previous, changePlaybackPosition, skipForward/skipBackward) using
    `map_remote_command` and an `Arc<Mutex<Option<u64>>>` (or equivalent) holding
    the latest `snapshot_track_identity` for track-scoped position commands,
    sending the mapped `PlatformCommand` through `sender.clone()`;
  - keep the Windows/other-target fallback `Self { commands, sender }` with
    `#[cfg(all(not(all(target_os = "linux", not(target_env = "ohos"))), not(target_os = "macos")))]`.
- **`PlatformBridge::update`**: add a `#[cfg(target_os = "macos")]` arm (and
  narrow the fallback `let _ = (...)` cfg the same way):
  - map `PlaybackStatus` to `macos::now_playing::PlaybackState`; build
    `NowPlayingState::normalized` with `track_id = snapshot_track_identity(snapshot)`,
    title, artist/album fallbacks (snapshot metadata then the `artist`/`album`
    arguments), `display_duration()`, `display_position()`, `snapshot.speed`;
    compute monotonic `now_ms` from the bridge epoch; call `publisher.decide`;
    on `Publish` push metadata/duration/elapsed/rate to
    `MPNowPlayingInfoCenter.default().nowPlayingInfo` and on `Clear` clear it
    (set `nowPlayingInfo` to `None`/stopped state); keep the latest track id in
    the shared remote-command state even when `decide` returns `None`;
  - map the snapshot to `IdleInhibitInput` (`Playing` + `source.is_some()` ->
    `PlayingMediaLoaded`; `Paused` -> `Paused`; other states ->
    `StoppedOrIdle`; feature disabled -> `FeatureDisabled`), call
    `IdleInhibitorState::decide`, perform `IOPMAssertionCreateWithName` on
    `Acquire` and call `on_acquire_result(success)`, store/clear the
    `IOPMAssertionID`, and call `IOPMAssertionRelease` on `Release`.
- **`PlatformBridge::shutdown`**: add a `#[cfg(target_os = "macos")]` arm that
  calls `IdleInhibitorState::shutdown`, releases the stored `IOPMAssertionID`
  if present, clears now-playing state, and releases native adapter handles
  (remote-command target tokens/status item). The existing `Drop` impl calls
  `shutdown`, so cleanup is covered there too.
- **`PlatformError`**: no new variant is strictly required by these pure
  modules; existing `PlatformError::Other(String)` is sufficient. Optionally add
  `#[cfg(target_os = "macos")] #[error("macOS platform error: {0}")] MacOs(String)`
  if Compass wants distinct IOKit/AppKit error reporting.
- **Always-on-top dispatch and exports**:
  - keep the shared `AlwaysOnTopOutcome` enum definition unchanged (macOS still
    compiles the `WaylandCompositorManaged` variant used by the UI's exhaustive
    match);
  - narrow the non-Linux `set_always_on_top` stub cfg to
    `#[cfg(all(not(all(target_os = "linux", not(target_env = "ohos"))), not(target_os = "macos")))]`;
  - add a `#[cfg(target_os = "macos")]` `set_always_on_top` arm (Compass writes
    the dispatch; native body can live in Tiller-owned
    `crates/lumina-platform/src/macos/always_on_top_native.rs`) that extracts
    `RawWindowHandle::AppKit`/`NSWindow`, locks the `AlwaysOnTopState`, calls
    `request`, applies `NSWindow::setLevel` (`NSFloatingWindowLevel`/
    `NSNormalWindowLevel`), converts local `AlwaysOnTopOutcome` to shared
    `AlwaysOnTopOutcome` (`Applied(bool)`/`Unsupported(String)`), and returns
    the shared enum. This needs `raw-window-handle.workspace = true` under the
    macOS target dependency table (already a workspace dependency, not a new
    crate);
  - leave the existing Linux `pub use window::{AlwaysOnTopOutcome,
    set_always_on_top};` unchanged; pure helper types stay under
    `lumina_platform::macos::*` (no conflicting crate-root re-export of the
    local `AlwaysOnTopOutcome`). If desired, non-conflicting helper types
    (`WindowLevel`, `WindowAvailability`, `AlwaysOnTopState`) may be re-exported
    from the crate root or left module-qualified.

### 2. Exact target-gated dependency list for macOS (**requested, not added**)

Add to root `Cargo.toml` `[workspace.dependencies]` (versions match the
currently resolved objc2 ecosystem in `Cargo.lock` where already present;
`objc2-media-player` and `objc2-io-kit` are new lock entries):

```toml
objc2 = "0.6.5"
objc2-foundation = "0.3.2"
objc2-app-kit = "0.3.2"
objc2-media-player = "0.3.2"
objc2-io-kit = "0.3.2"
objc2-core-foundation = "0.3.2"
block2 = "0.6.2"
```

Add to `crates/lumina-platform/Cargo.toml`:

```toml
[target.'cfg(target_os = "macos")'.dependencies]
raw-window-handle.workspace = true
objc2.workspace = true
block2.workspace = true
objc2-foundation = { workspace = true, features = [
    "NSAppleEventDescriptor",
    "NSAppleEventManager",
    "NSArray",
    "NSBundle",
    "NSData",
    "NSDictionary",
    "NSString",
    "NSURL",
] }
objc2-app-kit = { workspace = true, features = [
    "NSApplication",
    "NSEvent",
    "NSImage",
    "NSMenu",
    "NSMenuItem",
    "NSStatusBar",
    "NSStatusBarButton",
    "NSStatusItem",
    "NSWindow",
] }
objc2-media-player = { workspace = true, features = [
    "MPNowPlayingInfoCenter",
    "MPRemoteCommand",
    "MPRemoteCommandCenter",
    "MPRemoteCommandEvent",
    "MPRemoteControlTypes",
] }
objc2-io-kit = { workspace = true, features = ["pwr_mgt"] }
objc2-core-foundation = { workspace = true, features = [
    "CFDictionary",
    "CFNumber",
    "CFString",
] }
```

Notes: `block2` is required for `RcBlock` remote-command handlers;
`objc2-io-kit` `pwr_mgt` supplies the IOPMAssertion symbols; `raw-window-handle`
already has `AppKitWindowHandle` on 0.6 without a feature flag. If artwork
decoding needs `NSImage`/`NSData` on the main thread, the features above cover
it; add `objc2-user-notifications` later only if notifications are approved
(currently deferred per `docs/MACOS.md` on the macOS P3 branch).

### 3. `lumina-backend-mpv` `renderer_macos` cfg arm and libmpv link plan

- Add in `crates/lumina-backend-mpv/src/lib.rs`:
  ```rust
  #[cfg(target_os = "macos")]
  pub mod renderer_macos;
  ```
  (`renderer_macos.rs` is Tiller-owned future work, not part of this PR.)
- In `crates/lumina-backend-mpv/src/engine/mod.rs`:
  - add a macOS `RendererKind` variant (for example `Metal` with label
    `"Metal (CVPixelBuffer)"`, `is_gpu() == true`) when `renderer_macos` lands;
  - add `#[cfg(target_os = "macos")] Metal(MacRenderer<'a>)` to `Renderer<'a>`
    and its `kind`/`resize`/render/discard/flush match arms;
  - add a `#[cfg(target_os = "macos")]` arm to `create_renderer` selecting
    `renderer_macos::MacRenderer` with `SwRenderer` fallback as needed; narrow
    the current generic fallback and `Lifetime` cfg to exclude macOS so cfg
    arms remain exhaustive;
  - keep the existing software `MPV_RENDER_API_TYPE_SW` path as the baseline
    until the Metal/CVPixelBuffer renderer is verified on a Mac.
- Target-gated future macOS renderer dependencies (requested, not added; in
  `crates/lumina-backend-mpv/Cargo.toml`):
  ```toml
  [target.'cfg(target_os = "macos")'.dependencies]
  objc2.workspace = true
  objc2-foundation = { workspace = true, features = ["NSData", "NSString"] }
  objc2-app-kit = { workspace = true, features = ["NSView", "NSWindow"] }
  objc2-core-foundation = { workspace = true, features = ["CFDictionary", "CFString"] }
  objc2-core-graphics = "0.3.2"
  objc2-core-video = "0.3.2"
  objc2-metal = "0.3.2"
  objc2-io-surface = "0.3.2"
  block2.workspace = true
  ```
  (add `objc2-core-graphics`/`objc2-core-video`/`objc2-metal`/`objc2-io-surface`
  to `[workspace.dependencies]` at the same versions; these are already in
  `Cargo.lock` transitively via `rfd`/GPUI).
- **libmpv link plan**: `libmpv2-sys` 4.0.1's `build.rs` unconditionally emits
  `cargo:rustc-link-lib=mpv` and uses pregenerated bindings, with no
  pkg-config probe. On a macOS dev/CI host, install `libmpv` (for example
  `brew install mpv`) and make the linker find `libmpv.dylib` under
  `/opt/homebrew/lib` (or `/usr/local/lib` on Intel) via
  `RUSTFLAGS="-L/opt/homebrew/lib"` / `LIBRARY_PATH` and, at runtime for test
  binaries, an rpath or `DYLD_FALLBACK_LIBRARY_PATH`; verify `libmpv` is new
  enough for the 4-argument `loadfile` API (>= 2.3, see `loadfile_replace`).
  For distribution, bundle `libmpv.*.dylib` and non-system codec dylibs under
  `Contents/Frameworks`, rewrite install names/rpaths with `install_name_tool`
  (or a build-script link-arg rpath `@executable_path/../Frameworks`), sign
  nested dylibs first, and include LGPL/GPL notices (Tiller packaging work).

### 4. `lumina-core` shared requests

- **`HwDecMode::VideoToolbox` + capability query** (Compass-owned, requested):
  - add `HwDecMode::VideoToolbox` to `crates/lumina-core/src/backend.rs`;
    propose `as_mpv_value() -> "videotoolbox-copy"` (required copy-back for the
    software renderer; confirm against the macOS libmpv build),
    `as_str() -> "videotoolbox"`, `badge_label() -> "VT"`, include in
    `HwDecMode::ALL`, and accept aliases (`videotoolbox`, `videotoolbox-copy`,
    `vt`, `vtb`, maybe `h264_videotoolbox`) in `FromStr`; update backend/core
    tests and `docs/CONFIGURATION.md` as Compass requires; update the
    `lumina-app` `--hwdec` help text to list `videotoolbox`.
  - add a capability query on `PlaybackBackend` with a default implementation
    so existing test backends keep compiling, for example:
    ```rust
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct HwDecCapabilities {
        pub modes: Vec<HwDecMode>, // e.g. AutoSafe, VideoToolbox, Off
    }
    fn hwdec_capabilities(&self) -> HwDecCapabilities {
        HwDecCapabilities { modes: vec![HwDecMode::AutoSafe, HwDecMode::Off] }
    }
    ```
    `MpvBackend` on macOS should probe/confirm VideoToolbox availability (mpv
    property or FFmpeg/hwaccel probe) and report `VideoToolbox` when available;
    the UI can filter the hwdec menu using the query. Exact DTO/name can be
    adjusted by Compass as long as it stays pure `lumina-core`.
- **PATH-independent helper lookup** (Compass-owned, requested): Finder-launched
  macOS apps get a minimal `PATH` without `/opt/homebrew/bin` or
  `/usr/local/bin`. Update `export::detect_ffmpeg_binary` and
  `stream::detect_ytdl_binary` (both currently only search explicit config path
  or `PATH`) to probe deterministic macOS locations after the configured path
  check and before/alongside `PATH`:
  `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`, `/bin`, plus a bundled
  `Contents/Helpers` directory relative to the executable
  (`current_exe().parent().parent().join("Helpers")` for a `.app` layout).
  Keep explicit configured path precedence and the existing rule that a
  non-empty configured path that does not exist returns `None`; keep
  Windows `.exe` handling unchanged. Add pure helper tests with injected
  candidate directories rather than relying on host `/opt/homebrew`.

### 5. `lumina-app/src/main.rs` macOS startup hook (Compass-owned)

- Add a Tiller-owned future macOS module declaration (`mod macos;` at
  `crates/lumina-app/src/macos.rs` or `src/platform/macos/**` by agreement) and
  call its startup hook from `run()` on the main thread, before/around
  `gpui_platform::application().run(...)`:
  - install the `NSApplication` delegate (`define_class!` via `objc2` with
    `application:openFiles:`, `application:openURLs:` and
    `applicationShouldHandleReopen:hasVisibleWindows:`) or register
    `NSAppleEventManager` handlers for `kAEOpenDocuments`/`kAEGetURL`;
  - for each open event, extract path strings (`NSURL::path` or
    `absoluteString`), route through
    `open_file::route_open_inputs(InvocationRole::Primary, raw, false,
    &LaunchFlags::none())`, and send `PlatformCommand::OpenPaths { paths,
    enqueue: false }` followed by `PlatformCommand::Raise` through the existing
    unbounded `platform_sender` channel (create channel/bridge before app launch
    so early events are buffered; unbounded channel already preserves them);
  - `applicationShouldHandleReopen` should send `Raise` (matching existing UI
    behavior; revisit `ToggleWindow` only with owner UX approval); keep the
    regular activation policy and `cx.activate(true)` behavior unless changed
    by owner;
  - keep the existing CLI single-instance Unix-socket IPC path on macOS
    (`ipc.rs` is `cfg(unix)` and already compiles on macOS); do **not** forward
    `--hwdec`/`--software-render` to an existing instance — preserve the
    current rejection in `main.rs` and/or use `open_file::route_open_inputs`
    + `LaunchFlags` for parity; keep `LUMINA_NO_IPC` behavior unchanged;
  - ensure delegate chaining/coordination with GPUI's existing `NSApplication`
    delegate setup is verified on a Mac.

### 6. `.github/workflows/cross-platform.yml` macOS job extension (Helm/Compass)

Request extending the existing `macos` job on `macos-15` beyond
`cargo check --workspace --all-targets --locked`:
- install `mpv` (and `ffmpeg` if not already present) with Homebrew and expose
  `libmpv.dylib` to the linker/runtime, for example:
  ```yaml
  - name: Install macOS runtime dependencies
    run: brew install mpv ffmpeg
  - name: Run macOS unit and headless software-renderer tests
    env:
      LUMINA_RENDERER: sw
      LIBRARY_PATH: /opt/homebrew/lib
      DYLD_FALLBACK_LIBRARY_PATH: /opt/homebrew/lib
      RUSTFLAGS: "-L/opt/homebrew/lib -C link-arg=-Wl,-rpath,/opt/homebrew/lib"
    run: |
      cargo test -p lumina-platform --locked
      cargo test -p lumina-backend-mpv --locked
  ```
- keep the compile check job; run the pure-module unit tests through
  `cargo test -p lumina-platform --locked` once `pub mod macos;` is wired.
  Headless backend tests skip cleanly if `ffmpeg` lacks `libx264`; report skips
  rather than treating them as passes. macOS linking/GUI/Apple Event/media-key
  behavior remains unverified until run on the macOS runner/real hardware.
- Any workflow edit needs Helm/Compass approval; this PR does not touch
  `.github/**`.

### 7. Test-gating recommendation

Use `#[cfg(any(target_os = "macos", test))] pub mod macos;` in
`crates/lumina-platform/src/lib.rs` so Linux `cargo test -p lumina-platform`
executes all inline pure-module tests while non-macOS non-test libraries omit
the module. If Compass adds integration tests under
`crates/lumina-platform/tests/macos_pure.rs`, use unconditional
`pub mod macos;` (the pure modules are `std`-only and also compile on Windows
test targets). Keep native adapter modules inside `macos/mod.rs` gated with
`#[cfg(target_os = "macos")]`; no platform cfg is needed inside the four pure
modules. No test-only dependencies are needed.
