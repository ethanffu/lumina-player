# macOS platform modules (pure decision layer + native adapters)

This directory contains the self-contained, pure-Rust decision/mapping layer for
macOS platform integration, plus the macOS-only native adapters that implement
the Objective-C/AppKit/IOKit/MediaPlayer calls on top of it. The pure modules
use only `std` (and, for `render_policy.rs`, the pure parity/tone-mapping data
from `lumina_core`; no `crate::` imports, no Objective-C/AppKit/IOKit/
MediaPlayer FFI) so they compile and are unit-tested on Linux/Windows. The
`*_native` modules and their `#[cfg(target_os = "macos")]` declarations in
`mod.rs` keep Linux/test builds free of `objc2*` dependencies; native code is
compiled when Compass wires the target-gated macOS dependencies into
`lumina-platform`.

## Module API overview

| Module | Purpose | Key API |
| :--- | :--- | :--- |
| `now_playing.rs` | Now Playing metadata/state normalization, republish/clear decisions, remote-command mapping | `NowPlayingState::normalized`, `NowPlayingPublisher::decide` -> `NowPlayingAction`, `is_seek_jump`, `map_remote_command` -> `AppCommandIntent`, `relative_secs_to_micros`, `position_secs_to_micros` |
| `idle_inhibit.rs` | Idempotent `IOPMAssertion` lifecycle state machine with failure/retry handling | `IdleInhibitInput`, `IdleInhibitorState::decide` -> `IdleInhibitAction`, `on_acquire_result`, `retry`, `shutdown`, `status` |
| `always_on_top.rs` | Idempotent `NSWindow.level` decision and shared-outcome equivalent | `WindowLevel`, `WindowAvailability`, `AlwaysOnTopState::request` -> `AlwaysOnTopDecision { action, outcome }`, `mark_apply_failed`, `window_replaced` |
| `open_file.rs` | Ordered/deduplicated open-input normalization (paths + safe local `file://` URLs), primary/secondary routing, launch-flag rejection | `normalize_open_inputs`, `normalize_open_input`, `LaunchFlags::rejection_reason`, `route_open_inputs` -> `OpenRouteOutcome` / `OpenIntent` |
| `menu_bar.rs` | Menu bar `NSStatusItem` model, labels/tooltip formatting, ordered menu entries, tag and command mapping, status symbol selection | `MenuBarState`, `MenuLabels`, `MenuCommand`, `MenuBarAction`, `build_menu_entries`, `state_from_shared`, `action_for_menu_id`, `status_image_symbol`, `format_tooltip` |
| `notifications.rs` | Track-change notification payload formatter, lazy environment setup and duplicate/present state machine, delegate activation decisions, and bounded best-effort artwork policy | `TrackNotification`, `format_track_notification`, `format_track_notification_with_fallback`, `NotificationState::{decide_setup, decide, shutdown}`, `NotificationAction`, `NotificationDelegateState`, `NotificationActivation`, `decide_artwork_load`, `ArtworkFileInfo`, `ArtworkLoadDecision`, `MAX_ARTWORK_BYTES`, `ARTWORK_PATH_SUPPORTED` |
| `power.rs` | Native power-action strategy selection (`Suspend`/`Shutdown`/`LockScreen`), AppleScript sources and clean error/kern-return mapping | `MacPowerAction`, `PowerStrategy`, `applescript_source`, `map_call_result`, `map_kern_return`, `format_power_error` |
| `render_policy.rs` | macOS VideoToolbox-copy/Metal EDR HDR negotiation, tone-map/SDR fallback matrix, P010/BGRA pixel-format and colorspace mapping, presentation-layer lifecycle state, honest capability/`ParityFeature` reporting with explicit implementation input, and native error/fallback mapping (Item 37; host-runnable) | `HdrPreference`, `parse_hdr_preference`, `SourceColorInfo`, `DisplayCapabilities`, `RendererImplementation`, `HdrNegotiationInput`, `negotiate_hdr`, `decide_tone_map_fallback`, `ToneMapDecision`, `PixelFormatPlan`, `PresentationLayerState`, `capability_report`, `macos_capability_report(implementation)`, `macos_parity_capabilities(implementation)`, `RendererRuntimeState`, `active_capability_implementation`, `runtime_capability_report`, `RenderErrorCode`, `map_render_error` |

| `now_playing_native.rs` (macOS only) | MediaPlayer.framework publish/clear + remote-command registration | `NowPlayingBridge`, `RemoteCommandRegistration`, `build_now_playing_info`, `publish_now_playing`, `clear_now_playing`, `artwork_from_path`, `artwork_path_for_url` |
| `idle_inhibit_native.rs` (macOS only) | IOKit `IOPMAssertion` acquire/release around `IdleInhibitorState` | `IdleInhibitAdapter::{new, apply, retry, shutdown, status, is_active, is_failed, is_shut_down, assertion_id}`, `input_for_snapshot` |
| `always_on_top_native.rs` (macOS only) | `NSWindow.level` apply around `AlwaysOnTopState` | `set_always_on_top`, `window_replaced`, `current_level` |
| `menu_bar_native.rs` (macOS only) | `NSStatusItem`/`NSMenu` status item creation, menu/tooltip/image updates and action target | `install`, `is_installed`, `update_state`, `update_from_shared`, `shutdown` |
| `notifications_native.rs` (macOS only) | Lazy `NSUserNotificationCenter`/`NSUserNotification` track notifications (best-effort local `NSImage` decode attached via legacy `contentImage`, metadata-only fallback) and click-to-Raise delegate | `install`, `notify_track_change`, `notify_track_change_with_outcome`, `shutdown` |
| `power_native.rs` (macOS only) | Runtime-resolved IOKit sleep (+ AppleScript fallback), `login.framework` lock and AppleScript shutdown | `suspend`, `suspend_blocking`, `lock_screen`, `lock_screen_blocking`, `shutdown`, `shutdown_blocking` |
| `../../lumina-app/src/macos.rs` (macOS only) | macOS open-URL/reopen startup hook plus menu bar creation and notification sender registration using GPUI's `on_open_urls`/`on_reopen` | `macos::install(&gpui::Application, Sender<PlatformCommand>)`, `macos::handle_open_inputs` |

## Native adapter API (macOS-only, implemented in this directory)

All types below are in the `lumina_platform::macos::*_native` modules and are
compiled only with `#[cfg(target_os = "macos")]`; the pure modules stay
unconditional.

### `now_playing_native.rs`

```rust
pub fn build_now_playing_info(
    state: &NowPlayingState,
    artwork: Option<&MPMediaItemArtwork>,
) -> Retained<NSDictionary<NSString, AnyObject>>;
pub fn publish_now_playing(state: &NowPlayingState, artwork: Option<&MPMediaItemArtwork>);
pub fn clear_now_playing();
pub fn artwork_from_path(path: &Path) -> Option<Retained<MPMediaItemArtwork>>;
pub fn artwork_path_for_url(art_url: Option<&str>) -> Option<PathBuf>;

pub struct RemoteCommandRegistration;
impl RemoteCommandRegistration {
    pub fn register(sender: Sender<PlatformCommand>) -> Self;
    pub fn set_track_id(&self, track_id: Option<u64>);
    pub fn unregister(&mut self);
}
impl Drop for RemoteCommandRegistration { /* unregister */ }

pub struct NowPlayingBridge;
impl NowPlayingBridge {
    pub fn start(sender: Sender<PlatformCommand>) -> Self;
    pub fn update(
        &mut self,
        state: &NowPlayingState,
        artwork_path: Option<&Path>,
        now_ms: u64,
    ) -> NowPlayingAction;
    pub fn set_track_id(&self, track_id: Option<u64>);
    pub fn clear(&mut self);
    pub fn shutdown(&mut self);
}
impl Drop for NowPlayingBridge { /* shutdown */ }
```

- `NowPlayingBridge::start` registers `play`, `pause`, `togglePlayPause`,
  `nextTrack`, `previousTrack`, `changePlaybackPosition`, `skipForward` and
  `skipBackward` on `MPRemoteCommandCenter.sharedCommandCenter()` with `RcBlock`
  handlers; skip commands advertise preferred intervals `[10.0, 30.0]` seconds
  and send negative offsets for backward. `changePlaybackPosition` reads the
  shared latest track id (`Arc<Mutex<Option<u64>>>`) and maps through
  `map_remote_command`, so it emits `SetPositionForTrackMicros` when an id is
  known and legacy `SetPositionMicros` otherwise. Every handler sends the
  mapped `PlatformCommand` through the caller-supplied
  `crossbeam_channel::Sender<PlatformCommand>` and returns
  `Success`/`CommandFailed` to MediaPlayer.
- `update` sets the shared track id (`None` for stopped/idle), calls the pure
  `NowPlayingPublisher::decide`, then on `Publish` reloads/caches local artwork
  (best-effort; regular files <= 32 MiB, failures log warnings and publish
  metadata without artwork) and writes title/artist/album/duration/elapsed/rate/
  artwork plus `MPNowPlayingPlaybackState` to `MPNowPlayingInfoCenter.default()`.
  On `Clear` or stopped/idle state it sets `nowPlayingInfo` to `None` and
  playback state to `Stopped`.
- Main-thread expectations: construction, `update`, `clear` and `shutdown` are
  expected on the main thread (UI pump/`PlatformBridge::shutdown`/`Drop`);
  handler blocks only lock the track-id slot and send on the thread-safe
  channel. `shutdown`/`Drop` remove all command targets.

### `idle_inhibit_native.rs`

```rust
pub const ASSERTION_TYPE_NO_DISPLAY_SLEEP: &str = "PreventUserIdleDisplaySleep";
pub const ASSERTION_REASON: &str = "Lumina Player is playing media";

pub fn input_for_snapshot(
    status: PlaybackStatus,
    source_loaded: bool,
    feature_enabled: bool,
) -> IdleInhibitInput;

pub struct IdleInhibitAdapter;
impl IdleInhibitAdapter {
    pub const fn new() -> Self;
    pub fn apply(&mut self, input: IdleInhibitInput) -> IdleInhibitAction;
    pub fn retry(&mut self);
    pub fn shutdown(&mut self);
    pub const fn status(&self) -> IdleInhibitStatus;
    pub const fn is_active(&self) -> bool;
    pub const fn is_failed(&self) -> bool;
    pub const fn is_shut_down(&self) -> bool;
    pub const fn assertion_id(&self) -> Option<IOPMAssertionID>;
}
```

- `apply` runs `IdleInhibitorState::decide`; on `Acquire` it calls
  `IOPMAssertionCreateWithName` (`kIOPMAssertionLevelOn`, reason `CFString`) and
  reports success/failure with `on_acquire_result`, storing the assertion id
  only on success. On `Release`, `shutdown` and `Drop` it calls
  `IOPMAssertionRelease` for any stored id and clears it. Failures are logged
  and never abort playback. `objc2-io-kit` 0.3.2 does not export the
  `kIOPMAssertionType*` CFString constants, so the adapter uses the documented
  `PreventUserIdleDisplaySleep` literal (modern replacement for deprecated
  `NoDisplaySleep`). `input_for_snapshot` maps `Playing + loaded source` ->
  `PlayingMediaLoaded`, `Paused` -> `Paused`, other states -> `StoppedOrIdle`,
  and `feature_enabled == false` -> `FeatureDisabled`.

### `always_on_top_native.rs`

```rust
pub fn set_always_on_top<W: HasWindowHandle + HasDisplayHandle>(
    window: &W,
    enabled: bool,
) -> crate::AlwaysOnTopOutcome;
pub fn window_replaced();
pub fn current_level() -> Option<WindowLevel>;
```

- Locks the module-level `Mutex<AlwaysOnTopState>`, rejects non-main-thread calls
  with `Unsupported`, extracts `NSView` from `RawWindowHandle::AppKit` and its
  `window()` (`NSWindow`), then calls the pure `request`. `SetLevel(Floating)`
  applies `NSFloatingWindowLevel`; `SetLevel(Normal)` applies
  `NSNormalWindowLevel`. If the read-back level differs,
  `AlwaysOnTopState::mark_apply_failed` is called before returning
  `Unsupported`. Missing handles/windows/non-AppKit handles return
  `Unsupported(reason)`; `WaylandCompositorManaged` is never produced. Call
  `window_replaced()` when GPUI recreates the `NSWindow`.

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

## Host test command

The pure macOS modules are compiled and unit-tested on Windows/Linux/macOS via
Cargo (`crates/lumina-platform/src/lib.rs` gates `pub mod macos` on
`#[cfg(any(target_os = "macos", test))]`):

```bash
cargo test -p lumina-platform --locked
```

This runs all pure-module tests including the Item 17 menu bar/notification/
power tests and the Item 37 `macos::render_policy` tests. The older standalone
`rustc` mod harness no longer covers `render_policy.rs` directly because it
uses `lumina_core::{ParityCapabilities, ParityFeature, ToneMappingMode}`; use
Cargo tests instead. On non-macOS hosts the `#[cfg(target_os = "macos")]`
native adapters are skipped.

Formatting check:

```bash
rustfmt --edition 2024 --check \
  crates/lumina-platform/src/macos/mod.rs \
  crates/lumina-platform/src/macos/now_playing.rs \
  crates/lumina-platform/src/macos/idle_inhibit.rs \
  crates/lumina-platform/src/macos/always_on_top.rs \
  crates/lumina-platform/src/macos/open_file.rs \
  crates/lumina-platform/src/macos/menu_bar.rs \
  crates/lumina-platform/src/macos/notifications.rs \
  crates/lumina-platform/src/macos/power.rs \
  crates/lumina-platform/src/macos/render_policy.rs \
  crates/lumina-platform/src/macos/now_playing_native.rs \
  crates/lumina-platform/src/macos/idle_inhibit_native.rs \
  crates/lumina-platform/src/macos/always_on_top_native.rs \
  crates/lumina-platform/src/macos/menu_bar_native.rs \
  crates/lumina-platform/src/macos/notifications_native.rs \
  crates/lumina-platform/src/macos/power_native.rs \
  crates/lumina-app/src/macos.rs
```

## Requested Compass wiring and dependency list

Everything below is a **request** to Compass (shared paths are Compass-owned);
this task only adds `crates/lumina-platform/src/macos/**` and the new
`crates/lumina-app/src/macos.rs`. New dependencies are marked **requested, not
added**.

### 1. `crates/lumina-platform/src/lib.rs` changes (Compass-owned)

- **Module declaration / test gating**: add
  ```rust
  #[cfg(any(target_os = "macos", test))]
  pub mod macos;
  ```
  `macos/mod.rs` already gates the `*_native` submodules with
  `#[cfg(target_os = "macos")]`, so Linux `cargo test -p lumina-platform` and
  Windows test targets compile only the pure modules with zero `objc2*`
  dependencies, while macOS libraries compile both. If integration tests under
  `crates/lumina-platform/tests/` should import the pure API on Linux, use
  unconditional `pub mod macos;` instead; never gate the module with
  `#[cfg(target_os = "macos")]` alone.
- **Time and status imports**: widen
  `#[cfg(all(target_os = "linux", not(target_env = "ohos")))] use std::time::{Duration, Instant};`
  and the `PlaybackStatus` import to
  `#[cfg(any(all(target_os = "linux", not(target_env = "ohos")), target_os = "macos"))]`.
- **`PlatformBridge` fields**: add macOS-gated fields alongside the Linux ones:
  ```rust
  #[cfg(target_os = "macos")]
  macos_native: macos::now_playing_native::NowPlayingBridge,
  #[cfg(target_os = "macos")]
  macos_idle: macos::idle_inhibit_native::IdleInhibitAdapter,
  #[cfg(target_os = "macos")]
  macos_epoch: Instant,
  ```
  `NowPlayingBridge` owns the pure `NowPlayingPublisher`, the shared latest
  track-id slot, artwork cache and `RemoteCommandRegistration`;
  `IdleInhibitAdapter` owns the pure `IdleInhibitorState` and live
  `IOPMAssertionID`. Always-on-top state is the module-level
  `Mutex<AlwaysOnTopState>` inside `always_on_top_native`. Keep Linux fields
  unchanged.
- **`PlatformBridge::start_with_channel`**: add this macOS arm and narrow the
  non-Linux fallback to exclude macOS:
  ```rust
  #[cfg(target_os = "macos")]
  {
      let macos_native = macos::now_playing_native::NowPlayingBridge::start(sender.clone());
      let macos_idle = macos::idle_inhibit_native::IdleInhibitAdapter::new();
      Self {
          commands,
          sender,
          macos_native,
          macos_idle,
          macos_epoch: Instant::now(),
      }
  }
  #[cfg(all(
      not(all(target_os = "linux", not(target_env = "ohos"))),
      not(target_os = "macos")
  ))]
  {
      Self { commands, sender }
  }
  ```
  `NowPlayingBridge::start` registers all eight `MPRemoteCommandCenter`
  handlers with `RcBlock`s and sends mapped commands through `sender.clone()`.
  Construction is expected on the main thread.
- **`PlatformBridge::update`**: add this macOS arm and narrow the fallback
  `let _ = (...)` cfg the same way:
  ```rust
  #[cfg(target_os = "macos")]
  {
      use crate::macos::now_playing::NowPlayingState;
      use crate::macos::now_playing::PlaybackState;
      let _ = (playlist, tray);
      let playback_state = match snapshot.status {
          PlaybackStatus::Playing => PlaybackState::Playing,
          PlaybackStatus::Paused => PlaybackState::Paused,
          PlaybackStatus::Loading => PlaybackState::Loading,
          PlaybackStatus::Stopped => PlaybackState::Stopped,
          PlaybackStatus::Idle => PlaybackState::Idle,
      };
      let metadata = snapshot.metadata.as_ref();
      let state = NowPlayingState::normalized(
          playback_state,
          snapshot_track_identity(snapshot),
          &snapshot.title,
          metadata.and_then(|meta| meta.artist.as_deref()).or(artist),
          metadata.and_then(|meta| meta.album.as_deref()).or(album),
          snapshot.display_duration(),
          snapshot.display_position(),
          snapshot.speed,
      );
      let now_ms = self
          .macos_epoch
          .elapsed()
          .as_millis()
          .min(u128::from(u64::MAX)) as u64;
      let artwork_path = macos::now_playing_native::artwork_path_for_url(art_url);
      self.macos_native.update(&state, artwork_path.as_deref(), now_ms);
      let idle_input = macos::idle_inhibit_native::input_for_snapshot(
          snapshot.status,
          snapshot.source.is_some(),
          true,
      );
      self.macos_idle.apply(idle_input);
  }
  #[cfg(all(
      not(all(target_os = "linux", not(target_env = "ohos"))),
      not(target_os = "macos")
  ))]
  {
      let _ = (snapshot, playlist, artist, album, art_url, tray);
  }
  ```
  `NowPlayingState::normalized` + `NowPlayingBridge::update` drive the pure
  `NowPlayingPublisher::decide`, update the shared track id even on `None`,
  publish/clear `MPNowPlayingInfoCenter` and cache local artwork;
  `input_for_snapshot` + `IdleInhibitAdapter::apply` drive the pure
  `IdleInhibitorState` and IOKit assertion lifecycle. No feature-disable config
  exists today, so `feature_enabled` is `true`; wire a config gate there later
  if one is added.
- **`PlatformBridge::shutdown`**: add this macOS arm (the existing `Drop`
  calls `shutdown`, and both adapters are idempotent on repeated shutdown):
  ```rust
  #[cfg(target_os = "macos")]
  {
      self.macos_native.shutdown();
      self.macos_idle.shutdown();
  }
  ```
  `NowPlayingBridge::shutdown` clears now playing and unregisters all remote
  command targets; `IdleInhibitAdapter::shutdown` makes the pure state terminal
  and releases the stored `IOPMAssertionID`.
- **`PlatformError`**: no new variant is required; existing
  `PlatformError::Other(String)` is sufficient. Optionally add
  `#[cfg(target_os = "macos")] #[error("macOS platform error: {0}")] MacOs(String)`.
- **Always-on-top dispatch and exports**:
  - keep the shared `AlwaysOnTopOutcome` enum definition unchanged (the UI
    still matches `WaylandCompositorManaged` exhaustively);
  - narrow the non-Linux `set_always_on_top` stub cfg to
    `#[cfg(all(not(all(target_os = "linux", not(target_env = "ohos"))), not(target_os = "macos")))]`;
  - add the macOS wrapper:
    ```rust
    #[cfg(target_os = "macos")]
    pub fn set_always_on_top<
        W: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle,
    >(
        window: &W,
        enabled: bool,
    ) -> AlwaysOnTopOutcome {
        macos::always_on_top_native::set_always_on_top(window, enabled)
    }
    ```
    `always_on_top_native` already extracts `RawWindowHandle::AppKit` ->
    `NSView::window()` -> `NSWindow`, runs the pure `AlwaysOnTopState::request`,
    applies `NSFloatingWindowLevel`/`NSNormalWindowLevel`, calls
    `mark_apply_failed` on read-back mismatch, and returns shared
    `AlwaysOnTopOutcome::{Applied, Unsupported}` (never
    `WaylandCompositorManaged`);
  - leave the existing Linux `pub use window::{AlwaysOnTopOutcome,
    set_always_on_top};` unchanged; pure helper types stay under
    `lumina_platform::macos::*` with no conflicting crate-root re-export.

### 2. Exact target-gated dependency list for macOS (**requested, not added**)

Item 55's requested crate versions are correct and sufficient as a starting
point, but the native adapters require the following extra features beyond
that list. No additional crates are needed beyond Item 55's list.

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

Add to `crates/lumina-platform/Cargo.toml` (the macOS-only feature additions
are marked; the minimal feature set below was validated against
`objc2-* 0.3.2` with `default-features = false` and also works with defaults):

```toml
[target.'cfg(target_os = "macos")'.dependencies]
raw-window-handle.workspace = true
objc2.workspace = true
block2.workspace = true
objc2-foundation = { workspace = true, features = [
    "NSAppleEventDescriptor", # optional for future AppleEventManager work
    "NSAppleEventManager",
    "NSArray",
    "NSBundle",
    "NSData",
    "NSDictionary",
    "NSObject",  # NEW: NSMutableDictionary::insert/setObject:forKey:
    "NSString",
    "NSURL",
    "NSValue",   # NEW: exports NSNumber (0.3.2 has no NSNumber feature)
] }
objc2-app-kit = { workspace = true, features = [
    "NSApplication",
    "NSEvent",
    "NSImage",
    "NSMenu",
    "NSMenuItem",
    "NSResponder", # NEW: NSWindow/NSView structs + NSApplicationDelegate open methods
    "NSRunningApplication", # only if Compass calls setActivationPolicy itself; GPUI already sets Regular
    "NSStatusBar",
    "NSStatusBarButton",
    "NSStatusItem",
    "NSView",      # NEW: NSView::window() from RawWindowHandle::AppKit
    "NSWindow",
] }
objc2-media-player = { workspace = true, features = [
    "MPNowPlayingInfoCenter",
    "MPRemoteCommand",
    "MPRemoteCommandCenter",
    "MPRemoteCommandEvent",
    "MPRemoteControlTypes",
    "MPMediaItem",            # NEW: MPMediaItemProperty* keys + MPMediaItemArtwork
    "block2",                  # NEW: addTargetWithHandler + artwork request block
    "objc2-app-kit",           # NEW: NSImage for artwork
    "objc2-core-foundation",   # NEW: CGSize for artwork
] }
objc2-io-kit = { workspace = true, features = ["pwr_mgt"] }
objc2-core-foundation = { workspace = true, features = [
    "CFDictionary",
    "CFNumber",
    "CFString",
    "CFCGTypes", # NEW: CGSize for MPMediaItemArtwork bounds
] }
```

Notes:
- `objc2-media-player`'s `addTargetWithHandler:` method and
  `MPMediaItemArtwork::initWithBoundsSize:requestHandler:` are `cfg`-gated on
  the crate's `block2`, `MPRemoteCommandEvent`, `MPMediaItem`, `objc2-app-kit`
  and `objc2-core-foundation` features; if Item 55 leaves default features on
  these are already enabled transitively, but list them explicitly so a later
  `default-features = false` does not break the build.
- `objc2-app-kit`'s `NSWindow` and `NSView` structs and
  `NSApplicationDelegate`'s `application:openURLs:` / `openFiles:` /
  `applicationShouldHandleReopen:hasVisibleWindows:` methods are gated on the
  `NSResponder` feature; add `NSView` for the window extraction.
- `objc2-io-kit` `pwr_mgt` supplies `IOPMAssertionCreateWithName` /
  `IOPMAssertionRelease` / `IOPMAssertionID` / `kIOReturnSuccess`, but 0.3.2
  does not export the `kIOPMAssertionType*` `CFString` constants; the adapter
  uses the documented `"PreventUserIdleDisplaySleep"` literal.
- `raw-window-handle` 0.6 provides `AppKitWindowHandle` without a feature flag.
- `objc2-user-notifications` remains deferred until notifications are approved.
- `crates/lumina-app/Cargo.toml` needs **no new dependencies** for
  `src/macos.rs`: it uses already-present `gpui`, `lumina-platform`,
  `crossbeam-channel` and `tracing` (GPUI's public `on_open_urls`/`on_reopen`
  hooks back the Apple Event handling).
- **Merged Item 55 status (`be31bc6`)**: the target dependency table still omits
  the explicit features marked `NEW` above (`NSObject`/`NSValue`,
  `NSResponder`/`NSView`, `MPMediaItem`/`block2`/`objc2-app-kit`/
  `objc2-core-foundation`, `CFCGTypes`). It currently compiles because the
  workspace dependencies leave `default` features enabled, which transitively
  provide all of them (`cargo tree -p lumina-platform --target
  x86_64-apple-darwin -e features`). Add the explicit features if/when
  `default-features = false` is introduced so the native adapters do not break.

### 3. `lumina-backend-mpv` `renderer_macos` cfg arm and libmpv link plan

- Add in `crates/lumina-backend-mpv/src/lib.rs`:
  ```rust
  #[cfg(target_os = "macos")]
  pub mod renderer_macos;
  ```
  (`renderer_macos.rs` is Tiller-owned Item 37 work: implemented on this
  branch but not compiled by cargo until this declaration and the manifest
  dependency below land through Chord/Compass as a follow-up.)
- Add the macOS-target workspace dependency in
  `crates/lumina-backend-mpv/Cargo.toml` (no new external crate/lockfile
  package):
  ```toml
  [target.'cfg(target_os = "macos")'.dependencies]
  lumina-platform.workspace = true
  ```
- In `crates/lumina-backend-mpv/src/engine/mod.rs`:
  - add `RendererKind::Metal` with label `"Metal (IOSurface EDR)"` and
    `is_gpu() == true` for `EglPbo | Metal`;
  - add `#[cfg(target_os = "macos")] Metal(MacRenderer<'a>)` (existing
    lifetime) to `Renderer<'a>` and its `kind`/`resize`/`render`/
    `flush_pending`/`has_pending`/`discard_pending`/`update` match arms;
  - add a `#[cfg(target_os = "macos")]` arm to `create_renderer` selecting
    `renderer_macos::MacRenderer::new` with `SwRenderer` fallback as needed;
    narrow the current generic fallback and `Lifetime` cfg to exclude macOS so
    cfg arms remain exhaustive; keep `LUMINA_RENDERER=sw`/
    `force_software_renderer` forcing `SwRenderer`;
  - keep the existing software `MPV_RENDER_API_TYPE_SW` path as the baseline
    until the Metal/EDR renderer is verified on a Mac.
- `renderer_macos.rs` uses direct Objective-C runtime/framework FFI
  (`objc_msgSend`, Metal, QuartzCore, CoreGraphics, CoreFoundation, IOSurface,
  OpenGL/CGL) and `libmpv2-sys`; it needs **no new external crate** beyond the
  workspace `lumina-platform` dependency above (the old objc2-core-graphics/
  metal/io-surface dependency list is superseded by this direct FFI design).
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

### 5. `crates/lumina-app/src/main.rs` macOS startup hook (Compass-owned)

`crates/lumina-app/src/macos.rs` is implemented in this task. Its API is:

```rust
pub fn install(app: &gpui::Application, sender: Sender<PlatformCommand>);
pub fn handle_open_inputs(
    sender: &Sender<PlatformCommand>,
    raw_inputs: &[String],
) -> OpenRouteOutcome;
```

Wire it with these exact changes in `crates/lumina-app/src/main.rs` (no other
main.rs changes; CLI IPC/launch-flag rejection and `LUMINA_NO_IPC` stay as-is):

```rust
// Near the other module declarations:
#[cfg(target_os = "macos")]
mod macos;

// In run(), right after the unbounded platform channel is created:
let (platform_sender, platform_commands) = crossbeam_channel::unbounded::<PlatformCommand>();
#[cfg(target_os = "macos")]
let macos_platform_sender = platform_sender.clone();

// ... existing IPC setup, build_controller, apply_cli_media ...
let platform = PlatformBridge::start_with_channel(platform_sender, platform_commands);

let app = application().with_assets(gpui_kit_assets::AllAssets);
#[cfg(target_os = "macos")]
macos::install(&app, macos_platform_sender);
app.run(move |cx| {
    // existing closure unchanged (gpui_component::init, keymap::register,
    // open_window, cx.activate(true), ...)
});
```

- Why GPUI hooks instead of a custom `NSApplicationDelegate`: GPUI 0.3.0's
  `gpui_platform_macos` registers its own `GPUIApplicationDelegate` in
  `Platform::run` (replacing any delegate set earlier) and already implements
  `application:openURLs:` and
  `applicationShouldHandleReopen:hasVisibleWindows:`; it exposes
  `Application::on_open_urls(Vec<String>)` and `Application::on_reopen(...)`
  for these. `lumina-app/src/macos.rs::install` registers those hooks on the
  main thread before `run`, so they survive GPUI's delegate setup. Finder file
  opens arrive via `application:openURLs:` (AppKit does not call legacy
  `application:openFiles:` when the URL method is implemented); GPUI passes
  `NSURL.absoluteString` values (`file:///...` percent-encoded or remote URIs),
  which `open_file::route_open_inputs` already normalizes/decodes safely.
- `install` routes every `on_open_urls` batch through
  `open_file::route_open_inputs(InvocationRole::Primary, raw, false,
  &LaunchFlags::none())`, sends `PlatformCommand::OpenPaths { paths, enqueue:
  false }` followed by `PlatformCommand::Raise` on the existing unbounded
  channel (created before app launch, so early Finder launch events buffer
  until the UI consumes them), and routes `on_reopen` through the same helper
  with an empty input list -> `PlatformCommand::Raise`. GPUI invokes
  `on_reopen` only when no visible windows exist; with visible windows macOS
  itself activates the app. Revisit `ToggleWindow` only with owner UX approval.
- Activation policy: GPUI applies `NSApplicationActivationPolicyRegular` for
  windowed apps in `applicationDidFinishLaunching:`; `macos.rs` does not change
  the policy and leaves `cx.activate(true)` in `main.rs` unchanged.
- Launch flags: `macos.rs` never forwards `--hwdec` or `--software-render`
  (it passes `LaunchFlags::none()`); the existing Unix-socket IPC path in
  `main.rs` (`ipc.rs` is `cfg(unix)` and compiles on macOS) keeps its current
  launch-flag rejection and `LUMINA_NO_IPC` behavior unchanged.
- `cargo test -p lumina-app --locked` on macOS runs the `macos.rs` tests
  (open URLs route to `OpenPaths` then `Raise`; empty/reopen routes to `Raise`
  only). On non-macOS `#[cfg(target_os = "macos")] mod macos;` excludes the
  file, so Linux/Windows builds need no `objc2`/extra app dependencies.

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
executes all inline pure-module tests (including the Item 17 menu bar,
notification and power tests) while non-macOS non-test libraries omit the
module. If Compass adds integration tests under
`crates/lumina-platform/tests/macos_pure.rs`, use unconditional
`pub mod macos;` (the pure modules are `std`-only and also compile on Windows
test targets). Keep native adapter modules inside `macos/mod.rs` gated with
`#[cfg(target_os = "macos")]`; no platform cfg is needed inside the pure
modules. Native adapter unit tests (remote-command intent mapping, snapshot ->
idle-input mapping, AppKit level mapping, menu-bar command/label mapping,
notification install/shutdown idempotence, power strategy mapping) and the
`lumina-app/src/macos.rs` channel-routing tests are macOS-only. No test-only
dependencies are needed; the macOS-only `objc2`/`block2`/`raw-window-handle`
deps are already target-gated.
