# Ownership and cross-platform interface contracts

Status: owner-approved Phase 3 ownership matrix and interface rulings (2026-12-17, Item 46);
updated 2026-12-18 to reflect merged Phase 4 compile gates, cross-platform CI, macOS wiring and
OHOS gating on main `cdd62c3` or later (PRs #10–#14, #28, #30), and Beacon's ownership of shared
CI workflows, quality gates and shared documentation; updated 2026-12-18 for the owner-approved
route A mobile expansion (Item 93, Item 95 handoff), adding Android, iOS/iPadOS, mobile
shared-core and multi-form HarmonyOS ownership, the Phase 1 mobile CI jobs, and
`docs/PARITY.md` v1 (Item 105); updated 2026-12-18 (Item 113) to mark landed Android, iOS/iPadOS,
OHOS, mobile-core, Windows and macOS paths as existing and keep only genuinely future paths
planned; updated 2026-12-18 (Item 5) to add active module leads Prism (shared UI,
`crates/lumina-ui/**`) and Chord (shared `lumina-backend-mpv` core), moving those paths out of
Compass ownership while Compass retains `lumina-core`, the `lumina-platform` façade,
`lumina-app`, root manifests, interface contracts and icons; refreshed 2026-12-19 against current
`main` `4bd2cea` (PRs through #151) to record landed `docs/OHOS.md` (Lantern), Windows/macOS
platform renderers, macOS menu bar/notifications/native power wiring, `HwDecMode::D3d11va`, the
iOS simulator LuminaCoreKit XCTest in `cross-platform.yml`, Beacon-owned living
`docs/VERIFICATION.md`, and explicit root-manifest, shared engine, app and Linux packaging
ownership.

Current baseline: `main` `4bd2cea` (2026-12-19).

This document records who writes each path and the shared contracts that platform work must
respect. Paths marked **planned** do not exist yet; they describe the agreed location for future
platform modules or assets. Platform bots never edit gated shared paths directly: request the
change via Helm. Compass writes `lumina-core`, the `lumina-platform` façade, `lumina-app`, root
manifests, shared interface contracts and icons; Prism writes shared `lumina-ui`; Chord writes the
shared `lumina-backend-mpv` core; and Beacon writes shared CI workflows and shared documentation.

## Directory-level ownership

### Compass — shared core, platform façade, app and contracts (sole writer)

- `crates/lumina-core/**` — all shared core, including `backend.rs` (`PlaybackBackend`,
  `HwDecMode` including `D3d11va`, and future capability work), `playlist.rs`/`backend.rs` path
  and URI helpers, `process.rs`, `config.rs`, storage and tests.
- `crates/lumina-platform/` shared façade: `Cargo.toml`, `src/lib.rs` (`PlatformBridge`,
  `PlatformCommand`, `PlatformError`), `src/dialog.rs`, `src/power.rs`, `src/ipc.rs` (shared
  protocol and Unix transport), and future `cfg` wiring/transport changes.
- `crates/lumina-app` — shared entry and wiring: `src/main.rs` (startup, CLI and platform
  wiring) plus Compass-owned shared manifest/build files; Compass adds `cfg` arms and `mod`
  declarations. Tiller owns the landed `crates/lumina-app/src/macos.rs`; dedicated Windows app
  paths (`crates/lumina-app/src/windows.rs` / `src/platform/windows/**`) are **planned** under
  Rudder. Any new app platform path is added by agreement, with the platform owner writing its
  owned path and Compass wiring the shared `mod`/`cfg` declaration in `src/main.rs`.
- `crates/lumina-app/Cargo.toml` — Compass owns, except Anchor's scoped Linux metadata exception
  documented below.
- Root `Cargo.toml`, `Cargo.lock`, workspace membership and `.cargo/**` — Compass owns; platform
  bots route root-manifest, workspace-membership, lockfile or `.cargo/**` changes via Helm ->
  Compass.
- Shared interface contracts (source-level types and behavior documented below).
- `assets/icons/**`.

### Prism — UI module lead (active, owner-approved)

- `crates/lumina-ui/**` — all shared GPUI UI, including controls, modals, i18n (`src/i18n.rs`),
  theme and current Linux `cfg` blocks. Other owners request UI changes via Helm -> Prism.

### Chord — media engine module lead (active, owner-approved)

- `crates/lumina-backend-mpv/**` shared core: `Cargo.toml`, `src/lib.rs`, `src/frame.rs`,
  `src/engine/**`, `src/thumbnail.rs`, `src/video_probe.rs`, `src/renderer_sw.rs`
  (cross-platform software fallback). Shared playback-engine changes go via Helm -> Chord. The
  remaining engine files have non-overlapping platform ownership: Anchor owns
  `src/renderer_egl.rs`, `src/analysis.rs` and `tests/headless_playback.rs`; Rudder owns
  `src/renderer_windows.rs`; Tiller owns `src/renderer_macos.rs`; any other platform-specific
  renderer files belong to their platform owner.

### Beacon — CI, quality gates and shared documentation (sole writer)

- Shared CI workflows: `.github/workflows/ci.yml` (Ubuntu 24.04 format, lint and test job with
  desktop-entry/AppStream validation and release version parity, plus the MSRV check job on
  Rust 1.100, the `android-check` job running host format, locked `cargo check`, Clippy and
  tests for `lumina-backend-android` and `lumina-android-bridge`, and the `android-build` job
  running the Gradle/Compose Android app unit tests, lint and unsigned debug APK build on
  Ubuntu 24.04; read-only, no secrets/signing or artifact upload), `.github/workflows/cross-platform.yml` (`Cross-platform compile`: Windows
  `windows-latest` compile check, macOS `macos-15` compile check plus headless
  software-renderer tests for `lumina-platform` and `lumina-backend-mpv`, `windows-test`
  running `lumina-platform` tests on `windows-latest`, and `ios-simulator` on `macos-15` running
  host format/locked Clippy/tests for `lumina-backend-ios` and `lumina-ios-bridge`, an unsigned
  `xcodebuild` simulator build with `CODE_SIGNING_ALLOWED=NO`, and the unsigned LuminaCoreKit
  SwiftPM XCTest on an iOS simulator landed in PR #119),
  `.github/workflows/ohos.yml` (unsigned Ubuntu 24.04 OHOS `aarch64-unknown-linux-ohos` cargo check over `lumina-core`,
  `lumina-backend-ohos` and `lumina-ohos-bridge` with an extensible `CRATES` list, plus an
  unsigned ArkTS/HAP build job that builds `lumina-ohos-bridge`, runs `ohpm install --all` and
  `hvigorw assembleHap` in `ohos/` and verifies the packaged HAP and bridge `.so` via `unzip -l`,
  using cached Huawei CLT 5.1.0.840; approved PR #31; no signing, secrets, artifact upload or
  release) and
  `.github/workflows/quality.yml` (cargo-deny on pushes, PRs and a weekly schedule). The shared
  CI check workflows use read-only `contents: read` permissions, concurrency cancellation and no
  secrets/signing.
- Shared CI quality gates and configs (landed): action SHA pinning (all workflow `uses:` entries
  are commit-pinned), `.github/dependabot.yml` for GitHub Actions and Cargo, cargo-deny
  (`quality.yml` / `deny.toml`; advisories/bans/sources, no license checks) and the MSRV job
  (Rust 1.100 in `ci.yml`).
- Phase 1 mobile CI: `android-check` is present in `.github/workflows/ci.yml` (host format,
  locked check, Clippy and tests for the Android Rust crates; no release, signing or artifact
  upload), and `android-build` CI-verifies the Gradle/Compose Android app shell with Temurin JDK
  17, Android SDK 35/build-tools 35.0.0 and Gradle 8.13 running `gradle test lint assembleDebug`
  in `android/` (read-only, no secrets/signing, no artifact upload; the unsigned debug APK is not
  uploaded, and Android device/JNI/Media3 runtime remains **UNVERIFIED**).
  `ios-simulator` is present in `.github/workflows/cross-platform.yml` (macos-15 host format,
  locked Clippy and tests for `lumina-backend-ios` and `lumina-ios-bridge`, plus an unsigned
  `xcodebuild` simulator build with `CODE_SIGNING_ALLOWED=NO` and the unsigned LuminaCoreKit
  SwiftPM XCTest on an iOS simulator added in PR #119; read-only, no secrets, signing or
  artifact upload; CI simulator XCTest is landed, while simulator/device app runtime,
  AVFoundation behavior and signing remain **UNVERIFIED**). The OHOS unsigned HAP build in `.github/workflows/ohos.yml`
  has also landed. `.github/workflows/release-android.yml` stays with Skiff (**planned** and
  requiring later approval); `.github/workflows/release-ios.yml` stays with Sextant and is a
  landed gated draft workflow on `main` whose signing/release use requires later owner approval.
- Shared docs: `README*.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`, `AGENTS.md`,
  `NOTICE`, `LICENSE`, `docs/ARCHITECTURE.md`, `docs/CONFIGURATION.md`, `docs/FEATURES.md`,
  `docs/KEYBINDINGS.md`, `docs/PARITY.md`, `docs/TESTING.md`,
  `docs/VERIFICATION.md` (the Beacon-owned living verification register), `.agents/skills/**`,
  `.github/ISSUE_TEMPLATE/**`, `.github/PULL_REQUEST_TEMPLATE.md`.
- Shared interface/ownership docs, including this `docs/OWNERSHIP.md`.

### Anchor — Linux platform lead

- Current Linux modules: `crates/lumina-platform/src/{mpris,inhibit,niri,notify_desktop,tray,watcher,window}.rs`
  and `crates/lumina-platform/tests/mpris_metadata_signals.rs`.
- Linux EGL/headless integration: `crates/lumina-backend-mpv/src/renderer_egl.rs`,
  `crates/lumina-backend-mpv/src/analysis.rs`, `crates/lumina-backend-mpv/tests/headless_playback.rs`.
- Packaging: current Linux packaging directories `packaging/arch/`, `packaging/appimage/`,
  `packaging/docker/` and `packaging/scripts/`; future `packaging/linux/**` (**planned**).
  Existing platform packaging trees (`packaging/android/`, `packaging/ios/`, `packaging/macos/`,
  `packaging/windows/`) belong to their platform owners; `packaging/ohos/**` is **planned** and
  belongs to Lantern.
- `.github/workflows/release-linux.yml`, `.github/scripts/check-release-versions.sh` (release
  tooling owner; Beacon reviews changes affecting shared CI workflows).
- `crates/lumina-app/debian/**`. Scoped exception: Anchor may edit only the
  `[package.metadata.deb]` and `[package.metadata.generate-rpm]` blocks in
  `crates/lumina-app/Cargo.toml` after Helm approval (never `[dependencies]` or version;
  Compass reviews).
- `assets/linux/**`, `docs/PACKAGING.md` (Linux packaging doc; cross-platform packaging docs live
  under `packaging/<os>/` or each platform's doc page; shared doc edits go through Beacon).
- Linux tests and docs additions; shared doc edits via Helm/Beacon.

### Rudder — Windows platform lead

- Landed modules: `crates/lumina-platform/src/windows/**` (window always-on-top, named-pipe IPC
  implementation, SMTC/media keys, tray, notifications, idle inhibit, power), wired behind the
  shared façade. `crates/lumina-platform/Cargo.toml` target dependencies remain Compass-owned;
  Rudder supplies manifest requests.
- Landed: `crates/lumina-backend-mpv/src/renderer_windows.rs` (Rudder-owned Windows
  WGL/OpenGL FBO + double-PBO renderer; wired into the shared engine dispatch and
  `RendererKind::WglPbo` by Chord in PR #143, with `SwRenderer` fallback; Windows GPU/WGL runtime
  remains **UNVERIFIED**). Windows tests under `crates/lumina-platform/tests/windows_*.rs` are
  landed. The Windows named-pipe PCM analysis branch in Anchor-owned `analysis.rs` has also
  landed (Windows runtime remains **UNVERIFIED**).
- `crates/lumina-app/src/windows.rs` / `src/platform/windows/**` remain **planned** as dedicated
  Rudder-owned modules; current Windows startup wiring lives in shared
  `crates/lumina-app/src/main.rs` via Compass-owned `cfg` arms (Compass wires the `mod` in
  `main.rs`).
- Landed: `assets/windows/**`, `packaging/windows/**`, `.github/workflows/release-windows.yml`,
  `docs/WINDOWS.md`.

### Tiller — macOS platform lead

- Landed modules: `crates/lumina-platform/src/macos/**` (Now Playing/MPRemoteCommandCenter,
  IOPMAssertion idle inhibit, always-on-top, Apple Event/file-open, menu bar `NSStatusItem`,
  track-change notifications and native power actions). The menu bar, notifications and native
  power actions are wired into shared `PlatformBridge`/`power.rs` in PR #126; all device/runtime
  behavior remains **UNVERIFIED** on Mac hardware. `crates/lumina-app/src/macos.rs` is landed and
  Tiller-owned, while `crates/lumina-app/src/platform/macos/**` remains **planned**.
- Landed: `crates/lumina-backend-mpv/src/renderer_macos.rs` (Tiller-owned macOS
  VideoToolbox-copy + IOSurface/Metal EDR renderer; wired into the shared engine dispatch and
  `RendererKind::Metal` by Chord in PR #139, with `SwRenderer` fallback; real-Mac Metal/EDR/
  VideoToolbox runtime remains **UNVERIFIED**), with macOS tests in owned files landed where
  present.
- Landed: `assets/macos/**`, `packaging/macos/**` (Info.plist template, entitlements,
  bundle/DMG/signing scripts, cask template), `.github/workflows/release-macos.yml`,
  `docs/MACOS.md`.

### Skiff — Android platform lead (phone/tablet)

- Landed paths: `android/**`, `crates/lumina-backend-android/**`,
  `crates/lumina-android-bridge/**`, `packaging/android/**` and `docs/ANDROID.md`. Root workspace
  membership for both Android crates is Compass-owned; route any root-manifest changes via Helm ->
  Compass.
- Still **planned**: `assets/android/**` and `.github/workflows/release-android.yml` (stays
  Skiff-owned and requires later approval).

### Sextant — iOS/iPadOS platform lead

- iOS and iPadOS share one Swift/SwiftUI codebase; macOS stays Rust GPUI under Tiller with
  Tiller's scope unchanged.
- Landed paths: `ios/**`, `crates/lumina-backend-ios/**`, `crates/lumina-ios-bridge/**`,
  `packaging/ios/**`, `docs/IOS.md` and `.github/workflows/release-ios.yml` (gated draft
  workflow; stays Sextant-owned and requires later approval for signing/release). Root workspace
  membership for both iOS crates is Compass-owned; route any root-manifest changes via Helm ->
  Compass.
- Still **planned**: `assets/ios/**` (future icon source is Compass-owned
  `assets/icons/lumina-player.svg`).

### Keel — mobile shared core lead

- Landed mobile-only crate: `crates/lumina-mobile-core/**`, a root workspace member providing
  platform-agnostic media contracts (`media::{frame,thumbnail,probe}`) plus the std-only
  `host`/`session` skeleton, with no `lumina-core`, GPUI, libmpv or desktop dependencies.
- Additional mobile-only crates and the mobile FFI contracts between the shared Rust core and
  the mobile shells (for example UniFFI/FFI contract definitions inside Keel-owned crates)
  remain future Keel-owned scope; place any new paths via Helm/owner approval. Existing FFI
  bridges stay with their platform owners (`lumina-android-bridge`, `lumina-ios-bridge` under
  Skiff/Sextant; `lumina-ohos-bridge` under Lantern).
- Root `Cargo.toml`/`Cargo.lock`, workspace membership and existing shared interface contracts
  remain Compass-owned; existing shared crates stay with their owners (`crates/lumina-core/**`,
  `crates/lumina-platform/**` façade and shared `crates/lumina-app` entry/wiring with Compass
  (Tiller owns `crates/lumina-app/src/macos.rs`), `crates/lumina-ui/**` with Prism, and the shared
  `crates/lumina-backend-mpv/**` core with Chord).
- Keel proposals for shared crates, manifests or contracts go via Helm to the owning lead
  (Compass for core/platform/app/root manifests/contracts, Prism for UI, Chord for the shared
  playback engine); Keel never edits shared crates or root manifests directly.

### Lantern — HarmonyOS phone/tablet/PC platform lead

- Scope covers HarmonyOS phone, tablet and PC form factors; the HarmonyOS ownership below
  applies across all three forms.

- Landed: `ohos/**` Stage project (ArkTS/ArkUI, EntryAbility, resources, hvigor files, native
  glue), `crates/lumina-ohos-bridge/**` and `crates/lumina-backend-ohos/**` as root workspace
  members, and `docs/OHOS.md` (Lantern-owned platform summary; shared verification entries remain
  Beacon-owned via the W-D register flow).
- `crates/lumina-platform-ohos/**` remains **planned**; workspace membership and root manifests
  are edited by Compass after Helm/owner approval.
- Still **planned**: `packaging/ohos/**`, `assets/ohos/**` and future
  `.github/workflows/release-ohos.yml` (after approval). The landed shared
  `.github/workflows/ohos.yml` compile-check workflow is Beacon-owned.
- OHOS-only ArkTS strings first; i18n reconciliation goes through Helm -> Prism later.

### Package/bundle identifier root

- Owner decision 2026-12-18: `io.github.ethanffu.luminaplayer` is the root package/bundle
  identifier for Android, iOS and desktop packaging conventions. Exact per-platform identifiers
  follow each platform's documentation or decision.

### Gated shared paths — request via Helm, written by the owning shared lead or Beacon

Platform bots never edit these directly:

- Compass-written core, platform, app entry/wiring and root manifests: `crates/lumina-core/**`,
  the `crates/lumina-platform/**` shared façade, shared `crates/lumina-app` entry/wiring
  (`src/main.rs` and shared manifest/build files; `crates/lumina-app/src/macos.rs` is
  Tiller-owned, and Anchor's scoped `[package.metadata.deb]`/`[package.metadata.generate-rpm]`
  exception in `crates/lumina-app/Cargo.toml` is documented above), root
  `Cargo.toml`/`Cargo.lock`, workspace membership and existing shared interface contracts;
  core/platform/app/root manifests/contracts requests go via Helm -> Compass. New mobile-only
  crates and mobile FFI contracts inside Keel-owned crates are Keel-owned; Keel changes touching
  shared crates, manifests or contracts go via Helm to the owning lead.
- Prism-written shared UI: `crates/lumina-ui/**` (GPUI interface, controls, modals, i18n, theme);
  UI requests go via Helm -> Prism.
- Chord-written shared playback engine:
  `crates/lumina-backend-mpv/{Cargo.toml,src/lib.rs,src/engine/**,src/frame.rs,src/renderer_sw.rs,src/thumbnail.rs,src/video_probe.rs}`;
  shared playback-engine requests go via Helm -> Chord. Platform-specific engine files are
  non-overlapping: Anchor owns `crates/lumina-backend-mpv/{src/renderer_egl.rs,src/analysis.rs,tests/headless_playback.rs}`,
  Rudder owns `crates/lumina-backend-mpv/src/renderer_windows.rs`, Tiller owns
  `crates/lumina-backend-mpv/src/renderer_macos.rs`, and any other platform-specific renderer
  files belong to their platform owner.
- Beacon-written shared CI and docs: `.github/workflows/ci.yml`, `.github/workflows/cross-platform.yml`,
  `.github/workflows/ohos.yml`, `.github/workflows/quality.yml`, Phase 1 mobile CI
  (`android-check` and `android-build` in `ci.yml`; `ios-simulator` with LuminaCoreKit XCTest in
  `cross-platform.yml`), shared CI quality gates/configs, shared docs including the Beacon-owned
  living verification register `docs/VERIFICATION.md`, and `docs/OWNERSHIP.md` (full list in the
  Beacon section above).
  `.github/workflows/release-android.yml` stays with Skiff (**planned**, requiring later
  approval); `.github/workflows/release-ios.yml` stays with Sextant (landed gated draft on
  `main`; signing/release use requires later approval).
- `crates/lumina-platform/{Cargo.toml,src/lib.rs,src/dialog.rs,src/power.rs,src/ipc.rs}`.
- `crates/lumina-app/{Cargo.toml,src/main.rs}` (shared entry/wiring Compass-owned;
  `crates/lumina-app/src/macos.rs` is Tiller-owned, and Anchor's scoped `[package.metadata.deb]`/
  `[package.metadata.generate-rpm]` blocks are the only allowed edit to `Cargo.toml`).
- `assets/icons/**` (Compass-written). `.github/scripts/check-release-versions.sh` is Anchor-owned;
  cross-platform parity additions via Helm.

## Interface contracts

### Platform façade: `PlatformBridge`, `PlatformCommand`, `PlatformError`

- Source of truth: `crates/lumina-platform/src/lib.rs`.
- `PlatformBridge` (line 334) is a concrete façade, not a trait-object registry. Compass owns
  `src/lib.rs` and adds `cfg` arms/module declarations; Rudder and Tiller implement their own
  landed `src/windows/**` and `src/macos/**` modules behind it. Lantern's planned dedicated
  `crates/lumina-platform-ohos/**` crate, not shared façade modules, remains separate from the
  façade. Skiff's `crates/lumina-backend-android/**`/`crates/lumina-android-bridge/**`, Sextant's
  `crates/lumina-backend-ios/**`/`crates/lumina-ios-bridge/**`, and Keel's
  `crates/lumina-mobile-core/**` plus future mobile-only crates and FFI contracts inside them
  remain separate from this shared Compass-owned façade. Pure helpers should be extracted for
  testability.
- `PlatformBridge::start()` / `start_with_channel(sender, commands)` build the shared
  `crossbeam_channel` command channel. `commands()` and `sender()` let the IPC listener inject
  `PlatformCommand` values; `update(...)` pushes playback state to OS integrations;
  `watch_library_folders`, `notify_track_change`, `tray_watcher_active` and `shutdown` are the
  remaining façade entry points.
- `PlatformCommand` (line 84) carries UI-facing commands: transport/playback controls, track-
  scoped seeks (`SetPositionForTrackMicros` with `track_id`), volume/rate/loop/shuffle,
  `OpenUri`, `OpenPaths { paths, enqueue }`, `Raise`, `Quit`, `LibraryFolderChanged`, and
  `ToggleWindow`.
- `PlatformError` (line 129) has `Mpris`, `Dbus`, `Ipc` and `Other` variants. Thiserror strings
  are surfaced to logs/UI; do not silently swallow failures.
- Shared path/URI ownership: the single source of truth is `lumina-core` (Compass), and
  `lumina-platform::source_from_arg` uses those helpers. Windows drive-letter encoding
  (`file:///C:/...`), `file://localhost/...` decoding and canonical local UNC decoding
  (`file:////server/share/...`) are implemented and covered by tests
  (`encode_file_uri_emits_windows_drive_uri`, the `local_file_uri_path_for` /
  `windows_uri_helpers_handle_drive_unc_and_percent_encoding` cases and
  `source_from_arg_normalizes_windows_drive_and_unc_paths`); Windows runtime device behavior
  remains unverified beyond these tests.

### Single-instance IPC and `IpcRequest`

- Shared protocol: `crates/lumina-platform/src/ipc.rs`. `IpcRequest` (line 68) fields are
  `paths: Vec<String>`, `enqueue: bool` (serde default false), `hwdec: Option<String>` and
  `software_render: bool` (both serde-defaulted so older peers remain compatible).
  `with_launch_flags` attaches startup-only flags; `has_launch_flags` detects them.
- Launch-flag behavior in `crates/lumina-app/src/main.rs`: secondary invocations with `--hwdec`
  or `--software-render` probe for a running primary (`ipc::is_running()`) and report a clear
  error instead of silently dropping flags; the primary's IPC handler also rejects flagged
  requests defensively. Paths/enqueue requests become `PlatformCommand::OpenPaths` plus `Raise`.
- Shared protocol stays Compass-owned in `ipc.rs`, compiled on all platforms through the
  unconditional `pub mod ipc;` in `src/lib.rs`. Unix transport stays `#[cfg(unix)]` (Linux/macOS);
  non-Unix targets compile the shared protocol types plus no-transport stubs (`IpcServer::bind`
  returns unsupported, `is_running` is false, `send_request` returns `NotRunning`). Windows
  named-pipe transport is implemented under Rudder's `crates/lumina-platform/src/windows/**`
  behind the existing request/server API. Apple Event/file-open handling is implemented in
  Tiller's `crates/lumina-platform/src/macos/**` and `crates/lumina-app/src/macos.rs`, together
  with the `packaging/macos/Info.plist` template.
- `LUMINA_NO_IPC` remains supported: a non-empty value other than `0` disables the
  single-instance forward/bind path so each invocation runs standalone.

### Playback protocol: `PlaybackBackend`, `PlaybackCommand`, `PlaybackEvent`

- Source of truth: `crates/lumina-core/src/backend.rs`. DTOs are plain serde-serializable types
  and must stay free of desktop dependencies so Windows, macOS, Android, iOS and HarmonyOS
  builds can reuse the controller and state machine.
- `MediaSource` (line 83) is `LocalPath(PathBuf)`, `Uri(String)` or
  `FileDescriptor { fd, display_name }`. `storage_uri()` / `from_storage_uri()` define
  persisted identity; `file_uri()` uses the core file-URI encoder.
- `HwDecMode` (line 198) exposes `AutoSafe`, `VaApi`, `NvDec`, `Vulkan`, `VideoToolbox`
  (`hwdec=videotoolbox-copy`), `D3d11va` (`d3d11va-copy`, landed in PR #140) and `Off`.
  `PlaybackBackend::hwdec_capabilities()` returns `HwDecCapabilities { modes }` with a
  conservative `AutoSafe` + `Off` default; `MpvBackend` reports target-appropriate modes.
  Windows `MpvBackend` D3D11VA capability wiring and OHOS capability values remain follow-up
  shared-contract work (platform bots do not add these in core).
- `PlaybackCommand` (line 1375) covers load/transport, seek, volume/mute/speed, tracks,
  subtitles, `SetHwDecMode`, viewport resize, chapters/A-B loop, screenshot, frame stepping,
  transforms, deinterlace/tone mapping, audio delay/EQ/devices/normalization, network config,
  deband/interpolation/GLSL, preferred languages, audiophile controls and video crop.
- `PlaybackEvent` (line 1466) reports state, position/duration, metadata updates, tracks, stats,
  volume/speed, buffering, EOF, chapters, screenshot results, audio devices, warnings/errors,
  `LoadStarted`/`StopApplied`, and active subtitle cue changes.
- `PlaybackBackend` (line 1528) methods: `send_command`, `subscribe_events`, `shutdown`, and
  `sequences_events()` (default false). Backends sequence `LoadStarted`/`StopApplied` when they
  opt in. Errors use `CoreError` (`Backend`, `Storage`, `Io`, `Config`, `Metadata`,
  `InvalidInput`).
- `lumina-core/src/process.rs` stays platform-agnostic; Windows process spawning uses
  target-gated minimal Win32 FFI or an approved target dependency handled by Compass after
  Rudder's W4 design.
- Renderer baseline: Linux desktop uses the EGL/OpenGL FBO + PBO renderer (`renderer_egl.rs`),
  Windows uses the Rudder-owned WGL/OpenGL FBO + PBO renderer (`renderer_windows.rs`,
  `RendererKind::WglPbo`, wired in PR #143), and macOS uses the Tiller-owned Metal/IOSurface EDR
  renderer (`renderer_macos.rs`, `RendererKind::Metal`, wired in PR #139); each falls back to the
  shared software renderer (`renderer_sw.rs`) when forced (`LUMINA_RENDERER=sw`) or setup fails.
  Windows/macOS GPU, hardware-decode and EDR runtime remain **UNVERIFIED** on device/hardware;
  macOS also exposes explicit `HwDecMode::VideoToolbox`.

### Frame, thumbnail and probe contracts

- Source of truth (extracted, matrix ruling 8): `crates/lumina-mobile-core/src/media/` holds the
  platform-agnostic contracts, re-exported from `crates/lumina-backend-mpv/src/{frame,thumbnail,video_probe}.rs`
  so existing `lumina_backend_mpv` paths remain stable.
  - `crates/lumina-mobile-core/src/media/frame.rs`: `PixelFormat` (currently only `Bgra8`),
    `VideoFrame` (dimensions, stride, BGRA pixels, format, monotonic `pts_generation`) and
    `FrameExchange` (lock-light latest-frame slot, bounded reusable buffer pool, `publish`,
    `take_if_newer`, `take_latest`, `clear`).
  - `crates/lumina-mobile-core/src/media/thumbnail.rs`: `ThumbnailFrame`, the six public
    thumbnail constants and bucket/dimension helpers. The lazy isolated libmpv software
    `ThumbnailService` worker with quantized buckets and bounded cache remains in
    `crates/lumina-backend-mpv/src/thumbnail.rs`.
  - `crates/lumina-mobile-core/src/media/probe.rs`: `VideoProbeMetadata`, `VideoProbeRequest`
    (`uri`, `path`) and `VideoProbeResult` DTOs. `VideoProbeWorker` for background
    ffmpeg/libmpv metadata probing remains in `crates/lumina-backend-mpv/src/video_probe.rs`.
- `lumina-ui` imports these types through `lumina_backend_mpv` today:
  `video_canvas.rs:21` and `:181`, `player/mod.rs:22`, `player/probe_queue.rs:12`,
  `library_grid.rs:30`.
- Changes to existing shared crates or shared contracts follow the ownership flow above via
  Helm to the owning lead (Compass for core/platform/app/root manifests/contracts, Prism for UI,
  Chord for the shared playback engine); mobile-only crate and FFI contract changes are
  Keel-owned. The owning lead documents any further chosen boundaries before platform backends
  depend on them, and mobile FFI contract definitions may live inside Keel-owned mobile-only
  crates.
- Windows file-URI normalization/encoding is implemented in `crates/lumina-core/src/playlist.rs`
  and shared by `lumina-platform::source_from_arg`: drive paths encode as valid
  `file:///C:/...`, `file://localhost/...` decodes locally, and UNC paths use/decode the canonical
  `file:////server/share/...` form. Tests cover these helpers (the `encode_file_uri` drive test
  is Windows-gated; `local_file_uri_path_for` and Windows `source_from_arg` cases are covered by
  `playlist.rs`/`lumina-platform` tests); Windows runtime device behavior remains unverified
  beyond tests.

### Config, library paths and data compatibility

- Single source of truth: `crates/lumina-core/src/config.rs`. Constants: `lumina-player`
  (`APP_DIR_NAME`), `config.toml` (`CONFIG_FILE_NAME`), `library.db` (`DATABASE_FILE_NAME`).
- `config_dir()` honours `LUMINA_CONFIG_DIR`, otherwise resolves the platform config directory
  via `directories::BaseDirs` joined with `lumina-player`; `data_dir()` honours
  `LUMINA_DATA_DIR`, otherwise resolves the platform data directory via `BaseDirs`. On Linux
  these are the XDG locations (`$XDG_CONFIG_HOME` / `$XDG_DATA_HOME`); Windows/macOS resolve
  through the same `directories` crate. Env overrides exist for tests and portable installs.
- `config_file_path()` is `<config_dir>/config.toml`; `database_file_path()` is
  `<data_dir>/library.db`. Derived caches (`artwork-cache`, `thumb-cache`,
  `subtitles/extracted`, exports/screenshots) stay under the platform-resolved config/data
  directories.
- Compatibility contract: all platforms share the same `config.toml` schema and `library.db`
  schema. Preserve backward compatibility for existing config files and SQLite databases unless
  a schema migration is included and tested; config changes keep clamping/default behavior and
  never overwrite invalid/unreadable existing files. `lumina-core` documentation drift tests
  cover `docs/KEYBINDINGS.md` and `docs/CONFIGURATION.md`.
- Local `MpvBackend` layout: `crates/lumina-app/src/main.rs` loads `config_file_path()`, opens
  `LibraryDb::open(database_file_path())` (falling back to in-memory storage if opening fails),
  and wires `PlatformBridge` plus IPC into the shared command channel.

### OHOS target `cfg` contract

- The HarmonyOS target `aarch64-unknown-linux-ohos` reports `target_os = "linux"`,
  `target_env = "ohos"` and `target_family = "unix"` (confirmed by Compass survey-crossplat).
  Therefore `#[cfg(target_os = "linux")]` evaluates true on OHOS, and
  `#[cfg(not(target_os = "linux"))]` fallback stubs are not selected.
- Shared Linux/desktop gates must explicitly exclude OHOS: use
  `all(target_os = "linux", not(target_env = "ohos"))` and/or feature-based gating, or exclude
  OHOS from desktop workspace builds. No Linux desktop dependencies or `gpui_platform` Linux
  features may be compiled for OHOS.
- Merged C4-0 portability gating (PRs #10, #12, #13; main `47a03aa`): Linux-desktop-only target
  dependencies are gated with `cfg(all(target_os = "linux", not(target_env = "ohos")))`:
  `crates/lumina-app/Cargo.toml` (`gpui_platform` `wayland`/`x11` features only on Linux
  non-OHOS, plain `gpui_platform` elsewhere), `crates/lumina-backend-mpv/Cargo.toml`
  (`khronos-egl`, `gl`, `libloading`), and `crates/lumina-platform/Cargo.toml` (`image`, `tokio`,
  `zbus`, `mpris-server`, `parking_lot`, `raw-window-handle`, `x11rb`). Shared source gates use
  `all(target_os = "linux", not(target_env = "ohos"))` or the negated fallback in
  `crates/lumina-platform/src/lib.rs` and `power.rs`, `crates/lumina-backend-mpv/src/lib.rs` and
  `engine/mod.rs`, `crates/lumina-ui/src/player/mod.rs` and `actions.rs`, plus the shared
  always-on-top facade and cross-platform `ipc.rs` protocol/no-transport stubs.
- Remaining known OHOS cleanup (non-blocking): plain `target_os = "linux"` checks remain in shared
  `crates/lumina-backend-mpv/src/engine/mod.rs` (subtitle-font probe fast path) and
  `engine/commands.rs` (Linux `/proc/self/fd` descriptor path); they do not pull Linux desktop
  dependencies and can be converted to the OHOS-excluding predicate in a follow-up. Platform bots
  must still apply the `target_env = "ohos"` exclusion rule in all new code.
- `lumina-core` stays free of desktop-only dependencies and is the pure-Rust layer reused by the
  OHOS `lumina-backend-ohos` and `lumina-ohos-bridge` crates via `napi-ohos`; additional OHOS
  workspace crates (for example `crates/lumina-platform-ohos/**`) are **planned** under Lantern
  ownership with root manifest/workspace membership edits by Compass after approval.
