# Windows platform

Status: **Phase 4 Windows pilot — platform modules merged and wired into the app; unsigned
Windows packaging/release skeleton added; Windows runtime/device validation pending (2026-12-18,
main `16b31c2`).** Since the foundation landed,
`main` has merged the cross-platform compile checks (PR #14), the packaging/assets foundation
(PR #16), Windows resource embedding, file-URI normalization and Job Object process-tree
termination (PR #22), the W3 named-pipe IPC transport (PR #24), its crate wiring and Windows
integration tests (PR #25, #29), the power/inhibit/always-on-top modules (PR #34), the library
watcher (PR #35), tray and balloon notifications (PR #40), Windows target dependencies (PR #41,
#56), SMTC media controls (PR #44), the `PlatformBridge`/app wiring (PR #60), and the
`windows-test` CI job (PR #63).

Automated verification covers compilation on a hosted Windows runner, the Linux pure-logic test
suites, and the hosted Windows integration tests. **All Windows runtime/device behavior, libmpv
build/link, resource rendering, packaging/NSIS/MSI installation, the release-workflow build job
and release/signing steps remain UNVERIFIED on a real Windows 10/11 device.** The Windows
release workflow (`.github/workflows/release-windows.yml`) is an unsigned skeleton gated to
`workflow_dispatch` and `v*` tag pushes; it uploads unsigned workflow artifacts only and does not
create or update a GitHub Release. Signing, certificate/store publishing and winget are deferred;
SMTC artwork (`Storage_Streams`) is deferred. This PR changes `docs/WINDOWS.md`,
`packaging/windows/**`, `assets/windows/**` (including removing the duplicate manifest resource
from `lumina-player.rc` and the unused draft `lumina-player.manifest`) and adds
`.github/workflows/release-windows.yml`.

## Merged work map

| PR | Change |
| :--- | :--- |
| #14 | `Cross-platform compile` workflow: `Windows compile check` (`windows-latest` `cargo check --workspace --all-targets --locked`) and `macOS compile check`. |
| #16 | Packaging/assets foundation: `assets/windows/**`, `packaging/windows/**`, `docs/WINDOWS.md`. |
| #22 | Embedded Windows resources/GUI subsystem (`crates/lumina-app/build.rs`, `windows_subsystem`), Windows file-URI normalization and process-tree termination (`lumina-core`). |
| #24 | W3 named-pipe single-instance IPC transport and pure-logic tests (`windows/**`, `tests/windows_named_pipe_ipc.rs`). |
| #25 | Wired named-pipe IPC into `lumina-platform` (`pub mod windows`, IPC re-exports, target dependency). |
| #29 | Windows-only named-pipe integration tests (`tests/windows_named_pipe_ipc_win.rs`). |
| #34 | Power (`SetSuspendState`/`LockWorkStation`), idle inhibit (`SetThreadExecutionState`) and always-on-top modules. |
| #35 | Windows library folder watcher (`notify`). |
| #40 | Tray icon/menu service and balloon notifications (`Shell_NotifyIconW`). |
| #41, #56 | Windows target dependencies: `windows 0.61` for SMTC, expanded `windows-sys 0.61.2` features for IPC/power/tray/notify/always-on-top. |
| #44 | SMTC media-controls provider and pure logic. |
| #60 | `PlatformBridge` and `lumina-app` wiring for IPC, watcher, power, idle inhibit, always-on-top, tray, notifications and SMTC `attach_window`. |
| #63 | `windows-test` job (`Windows platform tests`, `cargo test -p lumina-platform --tests --locked` on `windows-latest`). |

## Current Windows state (verified from the Linux checkout)

### Build and CI

- **Compile checks:** `.github/workflows/cross-platform.yml` (`Cross-platform compile`) runs
  `Windows compile check` on `windows-latest` with
  `cargo check --workspace --all-targets --locked` (30-minute timeout) alongside `macOS compile
  check` on `macos-15`. It is compile-only: no libmpv link and no Windows runtime execution.
- **Windows tests:** the `windows-test` job in `cross-platform.yml` (`Windows platform tests`,
  added in PR #63) runs `cargo test -p lumina-platform --tests --locked` on `windows-latest`
  (20-minute timeout). It compiles and runs the Windows-only IPC integration suite plus the
  pure-logic suites on Windows. Its check was observed passing on PR #63's checks; this is a
  hosted-runner result, not Windows 10/11 device validation.
- **Quality gates:** `.github/workflows/quality.yml` runs `cargo-deny` (advisories, bans,
  sources) on PRs (PR #37, advisories resolved in PR #55); `CI` (`Format, lint and test`) runs
  fmt, clippy, desktop metadata checks, version parity and workspace tests on Ubuntu. Neither
  gate compiles or links Windows-only native code.
- **Packaging/assets:** `assets/windows/**` (`.rc`, `.ico`, icon generator) and
  `packaging/windows/**` (portable stage script, NSIS template, provisioning docs) are merged
  from PR #16. The unsigned release skeleton extends them with the NSIS script, WiX v4/v5 MSI
  source + `build-msi.sh`, `check-version-parity.sh` and `provision-libmpv.ps1`, and adds
  `.github/workflows/release-windows.yml`. Resource embedding is wired in
  `crates/lumina-app/build.rs` (PR #22); on the hosted `windows-latest` runner in PR #78 the
  resource script compiled and linked without the duplicate manifest error, but rendered
  resource/manifest inspection and installer/portable/zip/MSI behavior on a real Windows 10/11
  device remain **UNVERIFIED on Windows**.
- **Dependencies:** `Cargo.lock` resolves the Windows GPUI/windowing dependencies plus:
  - `lumina-platform`: target dependencies `notify`, `raw-window-handle`, `windows-sys 0.61.2`
    (`Win32_Foundation`, `Win32_Graphics_Gdi`, `Win32_Security`,
    `Win32_Security_Authorization`, `Win32_Storage_FileSystem`, `Win32_System_IO`,
    `Win32_System_LibraryLoader`, `Win32_System_Pipes`, `Win32_System_Power`,
    `Win32_System_Shutdown`, `Win32_System_Threading`, `Win32_UI_Shell`,
    `Win32_UI_WindowsAndMessaging`) and `windows 0.61` (`Media`, `Win32_System_WinRT`,
    `Win32_System_Com`, `Win32_Foundation`).
  - `lumina-core`: target `windows-sys 0.61.2` with Job Object/ToolHelp/threading features for
    process-tree termination (PR #22).
- **Cross-platform gating:** `lumina-backend-mpv` gates EGL/GL dependencies and `renderer_egl`
  to Linux desktop; other targets use the cross-platform software renderer (`renderer_sw.rs`,
  `MPV_RENDER_API_TYPE_SW`). On non-Linux targets `lumina-app` selects `gpui_platform` without
  Wayland/X11 features.
- **libmpv linking:** `libmpv2-sys 4.0.1` uses pregenerated bindings and emits
  `cargo:rustc-link-lib=mpv` with no pkg-config/header probe, so Windows linking needs a
  provisioned import library (`mpv.lib` / `libmpv.dll.a`) and a runtime `libmpv-2.dll` next to
  the executable (see
  [`packaging/windows/libmpv-provisioning.md`](../packaging/windows/libmpv-provisioning.md)).
  The release workflow provisions the pinned shinchiro dev archive via
  `packaging/windows/provision-libmpv.ps1`, which extracts `libmpv-2.dll` and generates the MSVC
  `mpv.lib` from DLL exports with `dumpbin`/`lib`; the compile/test CI jobs still do not link a
  release executable with libmpv. PR #78 ran the release workflow on the hosted `windows-latest`
  runner, where `provision-libmpv.ps1` generated `mpv.lib` and the release executable linked
  successfully against it; `dumpbin` inspection and DLL loading/runtime behavior on a real
  Windows 10/11 device remain **UNVERIFIED**.
- **Release pipeline:** the unsigned skeleton in `.github/workflows/release-windows.yml` exists
  with preflight version checks, pinned NSIS 3.13/WiX CLI 5.0.2/libmpv archive inputs, portable
  zip + NSIS + MSI builds and artifact upload. Its release trigger gates are `workflow_dispatch`
  or `v*` tag pushes (dispatch/tag-only in the final workflow); it uses read-only permissions,
  creates/updates no GitHub Release and uses no secrets or signing, and no signing/winget/store
  manifest exists. `packaging/windows/check-version-parity.sh` checks Cargo/`.rc`/tag parity (the
  shared `.github/scripts/check-release-versions.sh` is unchanged). PR #78 validation temporarily
  enabled a `pull_request` trigger (removed before merge); at validation commit `52fbf24` it ran
  the `preflight` and `windows` jobs green on hosted `windows-latest`: provisioning, release
  build/link, portable zip, NSIS and MSI builds, artifact checks and upload passed. Real Windows
  10/11 device runtime/install behavior remains **UNVERIFIED**.

### Platform and application code (wired on `main`)

- **`crates/lumina-platform/src/lib.rs`:** declares `#[cfg(target_os = "windows")] pub mod
  windows;`. `PlatformBridge` holds Windows inhibitor, watcher, tray, notifier and SMTC state.
  `start_with_channel` starts the inhibitor, watcher, tray and notifier; `attach_window`
  initializes SMTC on the first window handle; `update` drives inhibition, tray state and SMTC;
  `shutdown` tears all services down. Linux/macOS behavior is unchanged.
- **`crates/lumina-platform/src/ipc.rs`:** Windows targets re-export `IpcServer`, `is_running`
  and `send_request` from `crate::windows::ipc`; other non-Unix/non-Windows targets keep the
  protocol-types-only stub. `lumina-app/src/main.rs` already uses the shared
  `IpcServer`/`ipc::send_request` calls, `LUMINA_NO_IPC` and launch-flag rejection, so Windows
  single-instance forwarding is now active.
- **`crates/lumina-platform/src/power.rs`:** Windows targets delegate `suspend`, `lock_screen`,
  `suspend_blocking` and `lock_screen_blocking` to `crate::windows::power`.
- **`set_always_on_top`:** the Windows arm accepts
  `raw_window_handle::HasWindowHandle + HasDisplayHandle`, extracts the Win32 `HWND` and calls
  `windows::always_on_top::set_always_on_top_hwnd`. Linux/macOS arms are unchanged.
- **`crates/lumina-app/src/main.rs`:** declares
  `#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]` so release
  builds are GUI subsystem while debug builds keep the console; inside the `open_window` closure
  it calls `platform.attach_window(&*window)` so SMTC attaches to the live Win32 window.
- **Resource embedding:** `crates/lumina-app/build.rs` compiles
  `assets/windows/lumina-player.rc` via the Windows-only `embed-resource` build dependency; the
  `.rc` contains only the `.ico` and `VERSIONINFO` resources. GPUI's default `windows-manifest`
  feature embeds the single application manifest (`gpui/resources/windows/gpui.rc`); Lumina's
  `.rc` must not embed a second `RT_MANIFEST` resource (duplicate `MANIFEST` resource causes
  `CVTRES` `CVT1100` / `LNK1123` at link time). The unused draft
  `assets/windows/lumina-player.manifest` was removed; the active manifest is GPUI's (`asInvoker`,
  Windows 10 `supportedOS`, PerMonitorV2, `SegmentHeap`, Common-Controls v6), so the earlier draft's
  `longPathAware`/UTF-8 `activeCodePage`/root `assemblyIdentity` settings are not embedded unless
  GPUI's manifest is customized upstream.
- **Shared Windows fixes merged in PR #22:** `lumina-core/src/playlist.rs` encodes drive paths
  as `file:///C:/...` and UNC paths as `file:////server/share/...`, decodes
  `file:///C:/...`, `file://localhost/C:/...`, UNC/verbatim forms and normalizes separators;
  `lumina-platform::source_from_arg` shares that behavior. `lumina-core/src/process.rs` assigns
  the child and discovered descendants to a kill-on-close Job Object and terminates the tree via
  `TerminateJobObject` (with direct `TerminateProcess` fallback). The implementation assigns the
  job at kill time after a ToolHelp snapshot, so a descendant that detaches before the snapshot
  can still escape; spawn-time Job assignment would need a future shared contract change.
- **Still platform-limited / unverified on Windows:**
  - `lumina-backend-mpv` audio analysis (`analysis.rs`) is Unix-FIFO-only; non-Unix targets
    compile a no-op `AnalysisControl` stub, so the audio visualizer feed is inactive on Windows.
  - `detect_subtitle_font` returns the trimmed preferred font unchanged on non-Linux targets (no
    `fc-match`/`fc-list` probes); libmpv/harfbuzz font matching is unverified on Windows.
  - `lumina-app/src/main.rs` `configure_numeric_locale()` is a non-Unix no-op; libmpv's required
    C numeric locale must be verified at runtime on Windows.
  - `lumina-platform/src/dialog.rs` uses `rfd` for native dialogs; Windows dialog behavior is
    unverified on a device.
  - No `crates/lumina-backend-mpv/src/renderer_windows.rs` (planned WGL/ANGLE) exists yet; the
    pilot uses the shared software renderer plus `hwdec=auto-safe` (explicit `D3d11va`
    capability/enum work remains a shared contract item per `docs/OWNERSHIP.md`).

### Implemented Windows modules (`crates/lumina-platform/src/windows/**`)

All modules are declared in `windows/mod.rs`; each has a `*_logic.rs` file with std-only helpers
compiled on Linux via `#[path]` in integration tests (and recompiled/run on Windows by
`windows-test`).

| Module (PR) | Implementation and test coverage |
| :--- | :--- |
| `ipc` / `ipc_logic` (#24, wired #25, tests #29) | Named-pipe transport: `IpcServer::{bind, bind_with_handler, bind_at, requests, pipe_name, shutdown}`, `is_running{,_at}`, `send_request{,_to}`, `pipe_name`, `RequestHandler`. Per-user pipe `\\.\pipe\lumina-player-<SID>` (fallback identity encoding and FNV-1a over-length fallback), `LUMINA_PIPE` override, `LUMINA_NO_IPC`, owner-only DACL `D:P(A;;GA;;;<SID>)`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, byte-mode overlapped I/O, 1500 ms per-client timeout, 64-client cap, `PIPE_REJECT_REMOTE_CLIENTS`, busy/stale probe classification and defensive launch-flag rejection. Pure logic in `ipc_logic.rs` (`tests/windows_named_pipe_ipc.rs`); Windows integration suite `tests/windows_named_pipe_ipc_win.rs`. |
| `inhibit` / `inhibit_logic` (#34) | `Inhibitor::{start, set_active, is_active, shutdown}` using `SetThreadExecutionState` with `ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED` while active and `ES_CONTINUOUS` on release; thread-affine and idempotent. Pure logic tested by `tests/windows_power_inhibit_logic.rs`. |
| `power` / `power_logic` (#34) | `suspend_blocking` via `SetSuspendState(false, false, false)` and `lock_screen_blocking` via `LockWorkStation`; returns clean non-fatal `PlatformError::Other` on failure with Win32 error classification. Pure logic tested by `tests/windows_power_inhibit_logic.rs`. |
| `always_on_top` / `always_on_top_logic` (#34) | `set_always_on_top_hwnd(hwnd, enabled)` toggles `WS_EX_TOPMOST` while preserving other extended-style bits (`Get/SetWindowLongPtrW`) and updates z-order with `SetWindowPos` (`SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER`); rejects null HWND. Pure logic tested by `tests/windows_power_inhibit_logic.rs`. |
| `tray` / `tray_logic` (#40) | `TrayService::{start, update, is_watcher_active, shutdown}` on a dedicated message-only window thread using `Shell_NotifyIconW`; menu actions Show/Hide, Play/Pause, Next, Previous and Quit map to `PlatformCommand`; localized tooltip/menu labels and shell-restart re-add. Pure logic tested by `tests/windows_tray_notify_logic.rs`. |
| `notify` / `notify_logic` (#40) | `DesktopNotifier::{start, notify, shutdown}` presenting track changes as `Shell_NotifyIconW` balloons (`NIF_INFO`) anchored to a hidden message-only window; best-effort (never panics), localized fallback formatting and Win32 buffer truncation. Balloons do not display artwork (`ARTWORK_PATH_SUPPORTED = false`). Pure logic tested by `tests/windows_tray_notify_logic.rs`. |
| `watcher` / `watcher_logic` (#35) | `LibraryWatcher::{start, start_with_debounce, set_folders, shutdown}` using the `notify` crate recursive Windows watcher with a ~1.5 s debounce; emits `PlatformCommand::LibraryFolderChanged`. Pure logic covers debounce, case-insensitive Windows root containment (including UNC/verbatim paths), hidden paths and event normalization (`tests/windows_watcher_logic.rs`). |
| `smtc` / `smtc_logic` (#44) | `SmtcService::{start(hwnd, sender), update, shutdown}` obtains controls via `CLSID_SystemMediaTransportControlsInterop::GetForWindow` on a COM STA, updates metadata/playback status/timeline/rate only on significant changes, maps hardware/UI buttons (Play, Pause, Stop, Next, Previous) to `PlatformCommand`, and reports non-fatal classified errors. Pure logic tested by `tests/windows_smtc_logic.rs`. Artwork via `Storage_Streams` is deferred. |

## Rollout status (Phase A/B/C)

- **Phase A (post-wiring compile check):** complete. The Windows compile check compiles the
  active `windows/**` modules after PR #25/#41/#56/#60; PR #63 checks show `Windows compile
  check` passing.
- **Phase B (automated Windows test job):** complete. `windows-test` merged in PR #63; PR #63
  checks show `Windows platform tests` passing on `windows-latest`. This runs the Windows-only
  IPC integration suite and pure-logic suites, not device-level UI/Explorer/installer behavior.
- **Phase C (manual Windows 10/11 device validation):** pending and **UNVERIFIED**. Keep every
  device item below unchecked until a person records the result with Windows build, session type
  and test commit.

## Release and distribution (unsigned Windows skeleton)

Status: **unsigned skeleton / UNVERIFIED on Windows.** Nothing here is signed, published to a
GitHub Release, winget or the Microsoft Store, or validated on a Windows 10/11 device. Signing,
certificates, secrets, store/MSIX publishing, winget manifests and auto-update remain deferred;
no pipeline step references any certificate, secret or signing key.

### Workflow and trigger gates

`.github/workflows/release-windows.yml` is the Rudder-owned Windows release workflow. Its release
trigger gates are:

- `workflow_dispatch` (manual), or
- a `v*` version tag push (the tag must match `Cargo.toml` / Windows resources).

PR #78 validation temporarily enabled a `pull_request` trigger to run `preflight` and the
`windows` packaging job on the PR; that temporary trigger was removed before merge, so the final
workflow is gated to `workflow_dispatch`/`v*` tags only. The validation run at commit `52fbf24`
(run 50276759213) recorded `Preflight checks` and `Windows x64 (unsigned zip + NSIS + MSI)` green.

It has top-level `permissions: contents: read`, pinned action commit SHAs with version comments,
and two jobs:

1. **`preflight`** (`ubuntu-24.04`): runs `.github/scripts/check-release-versions.sh` (repository
   parity including optional tag check) and `packaging/windows/check-version-parity.sh` (Cargo
   version vs `assets/windows/lumina-player.rc` / tag), checks shell syntax for the Windows
   packaging scripts, checks that `assets/windows/lumina-player.rc` embeds no `RT_MANIFEST`
   resource (GPUI supplies the single application manifest), parses `lumina-player.wxs` as XML,
   and checks the `.ico` exists.
2. **`windows`** (`windows-latest`, needs preflight): installs pinned NSIS 3.13 from the
   SourceForge zip (SHA-256 `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8`) and
   WiX CLI 5.0.2 via `dotnet tool install`; runs `provision-libmpv.ps1` to download the pinned
   shinchiro dev archive
   (`mpv-dev-x86_64-20261210-git-afd386480c.7z`, SHA-256
   `9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5`), verifies the hash,
   extracts `libmpv-2.dll` and generates MSVC `mpv.lib`; builds
   `cargo build --release --locked -p lumina-app --bin lumina-player` with
   `RUSTFLAGS=-L native=<mpv>/lib`; stages the portable zip; builds the NSIS installer and WiX
   MSI; verifies artifact presence, zip folder contents, PE `MZ` magic for the executable/DLL/
   installer and OLE compound-document magic for the MSI; writes `SHA256SUMS`; and uploads the
   unsigned artifacts as the workflow artifact `lumina-player-windows-x64-unsigned` (14-day
   retention).

The workflow does **not** create or modify a GitHub Release and does not upload to winget or a
store. (The Linux release workflow keeps its existing tag-triggered GitHub Release publication
behavior for Linux packages.)

### Artifacts and unsigned labeling

Artifacts are written under `dist/windows/` with `unsigned` in every filename and in the Windows
wizard/branding text:

| Artifact | Format / producer |
| :--- | :--- |
| `Lumina_Player-<version>-win64-unsigned-portable.zip` | Portable zip staged by `packaging/windows/stage-windows-portable.sh` (`Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}`). |
| `Lumina_Player-<version>-win64-unsigned-setup.exe` | NSIS 3 per-user installer (`packaging/windows/lumina-player.nsi`). |
| `Lumina_Player-<version>-win64-unsigned.msi` | WiX v5 per-user MSI (`packaging/windows/lumina-player.wxs` via `packaging/windows/build-msi.sh`). |
| `SHA256SUMS` | SHA-256 checksums for the three artifacts above. |

All three formats use the same staged payload directory so they cannot drift apart. The workflow
artifact name also ends in `-unsigned`. These files are unsigned: Windows SmartScreen/Defender
reputation warnings are expected; no Authenticode signature, timestamp or certificate is
included.

### Triggering the workflow

After the workflow is on the default branch, trigger it manually or by version tag:

```bash
gh workflow run release-windows.yml --ref main
# or, where a version tag push is intentionally authorized:
git tag v0.1.0 && git push origin v0.1.0
```

A tag run verifies the tag against the workspace version and Windows resource versions. Both
triggers upload only unsigned workflow artifacts (no GitHub Release publication).

### Manual/offline build

See [`packaging/windows/README.md`](../packaging/windows/README.md) for the manual Windows build
steps (`provision-libmpv.ps1`, `stage-windows-portable.sh`, `makensis`, `build-msi.sh`),
prerequisites and overrides. `packaging/windows/libmpv-provisioning.md` documents the pinned
archive and alternative provisioning. No Windows binaries or libmpv/ffmpeg/yt-dlp runtime files
are committed to the repository; ffmpeg and yt-dlp remain optional user-provisioned tools
(see [`packaging/windows/external-tools.md`](../packaging/windows/external-tools.md)).

### Verified vs UNVERIFIED for this skeleton

- **Verified on Linux (static/host checks):** shell syntax (`bash -n`) for
  `packaging/windows/{stage-windows-portable.sh,build-msi.sh,check-version-parity.sh}` and
  `assets/windows/generate-icon.sh`; Python YAML parsing of `release-windows.yml`; XML
  well-formedness of `packaging/windows/lumina-player.wxs`; `packaging/windows/check-version-parity.sh`
  (Cargo/`.rc`/tag parity); `git diff
  --check`; synthetic-PE smoke run of the portable stage script into a temporary directory;
  inspection of the pinned shinchiro archive layout and SHA-256 on Linux; `cargo fmt --all --
  --check` (no Rust changes).
- **Verified in hosted CI on PR #78:** required repository checks (`Format, lint and test`,
  `MSRV check (Rust 1.100)`, `Windows compile check`, `Windows platform tests`,
  `macOS compile check`, `OHOS compile check`, `cargo-deny`). During PR #78 validation, a
  temporary `pull_request` trigger (removed before merge) ran `Release Windows packages` green on
  validation commit `52fbf24` (`Preflight checks` and `Windows x64 (unsigned zip + NSIS + MSI)` on
  `windows-latest`): the
  pinned libmpv archive was provisioned and `mpv.lib` generated, the release executable built and
  linked (including the duplicate `RT_MANIFEST`/`CVT1100` fix), the portable zip staged, NSIS
  3.13 and WiX CLI 5.0.2 MSI built, artifact layout/magic/`SHA256SUMS` checks passed, and the
  unsigned workflow artifact uploaded.
- **UNVERIFIED on a Windows 10/11 device/runtime:** the `release-windows.yml` hosted-runner
  packaging job passed, but real-device behavior remains unverified: actual runtime/UI/playback
  behavior, `dumpbin` inspection and DLL loading of the provisioned `libmpv-2.dll`, resource/
  manifest rendering (`mt.exe`, Explorer properties, PerMonitorV2/DPI), portable zip smoke test,
  NSIS install/upgrade/uninstall/Start Menu/ARP behavior, MSI install/repair/upgrade/uninstall
  and per-user ARP behavior, `workflow_dispatch`/`v*` trigger paths, libmpv/ffmpeg/yt-dlp
  provisioning on a real host, code signing/Authenticode/timestamping/SmartScreen reputation,
  Microsoft Store/MSIX packaging/publishing and winget, and any actual GitHub Release asset
  publication. The detailed unchecked device checklist remains below.

## Planned architecture (remaining Phase 4 Windows work)

- **UI:** reuse `lumina-ui` on GPUI's Windows backend (present).
- **Playback:** reuse `lumina-backend-mpv` with the shared software renderer and
  `hwdec=auto-safe`; a later Rudder-owned
  `crates/lumina-backend-mpv/src/renderer_windows.rs` (WGL/ANGLE FBO+PBO) would wire through
  Compass-owned `lib.rs`/engine cfg points. Explicit `D3d11va` capability/enum work remains a
  shared contract item per `docs/OWNERSHIP.md`.
- **Platform integration:** all pilot modules (named-pipe IPC, SMTC/media keys, tray,
  notifications, idle inhibit via `SetThreadExecutionState`, power actions, always-on-top and
  library watching) are merged and wired behind `PlatformBridge`/`PlatformCommand`/
  `PlatformError`. Remaining gaps are runtime validation, SMTC artwork (`Storage_Streams`), and
  optional Windows-native audio-analysis/font/locale work.
- **App wiring:** `lumina-app` attaches SMTC to the window, embeds Windows resources and uses
  the GUI subsystem for release builds (PR #22, #60). `packaging/windows/check-version-parity.sh`
  now checks the workspace version against `assets/windows/lumina-player.rc` and the optional tag
  in the Windows release workflow; the value remains manual to update (currently `0.1.0`) until
  version bumps update it automatically.
- **Packaging:** pilot = portable zip + per-user NSIS installer + per-user WiX MSI (unsigned
  skeleton) sharing one staged payload. `.github/workflows/release-windows.yml` builds and
  uploads unsigned workflow artifacts on `workflow_dispatch`/`v*` tags only; signing,
  GitHub Release attachment, store/winget publishing, Windows device validation and any
  shared `.github/scripts/check-release-versions.sh` extension remain separate follow-ups.

## Ownership boundaries

| Owner | Windows-relevant paths |
| :--- | :--- |
| **Rudder** (Windows lead) | Modules under `crates/lumina-platform/src/windows/**`, planned `crates/lumina-backend-mpv/src/renderer_windows.rs`, `crates/lumina-app/src/windows.rs` / `src/platform/windows/**`; `assets/windows/**`, `packaging/windows/**`, `docs/WINDOWS.md`, `.github/workflows/release-windows.yml` (unsigned skeleton). |
| **Compass** (shared foundation/quality) | `crates/lumina-core/**`, `crates/lumina-ui/**`, shared `crates/lumina-platform/{Cargo.toml,src/lib.rs,src/dialog.rs,src/power.rs,src/ipc.rs}`, shared `crates/lumina-backend-mpv` files, `crates/lumina-app/{build.rs,Cargo.toml,src/main.rs}`, root `Cargo.toml`/`Cargo.lock`, `.github/workflows/*`, shared docs, `assets/icons/**`. Platform bots request changes via Helm; Compass writes them. |
| **Anchor** | Linux modules and `packaging/**` Linux content, `.github/workflows/release-linux.yml`, `.github/scripts/check-release-versions.sh` (cross-platform parity additions via Helm). |
| **Tiller / Lantern** | macOS (`packaging/macos`, `assets/macos`, `docs/MACOS.md`) and HarmonyOS paths; Windows work does not touch them. |

All merged Windows PRs above respected these boundaries; `docs/WINDOWS.md` is Rudder-owned and
this docs PR edits only that file.

## Build and runtime dependencies

### Build-time (Windows host)

- Current workspace MSRV: Rust 1.100 (edition 2024), Windows x64 target
  (`x86_64-pc-windows-msvc` or `-gnu`).
- A provisioned libmpv import library and headers; link path via
  `RUSTFLAGS=-L native=<libmpv>/lib` (or equivalent). See
  [`packaging/windows/libmpv-provisioning.md`](../packaging/windows/libmpv-provisioning.md).
- Resource compiler (`rc.exe` from the Windows SDK or LLVM `llvm-rc`) for the wired
  `embed-resource` build step (`assets/windows/lumina-player.rc`).
- Optional packaging tools used only on a Windows runner/device: NSIS 3.x (`makensis`), WiX v5
  CLI (`wix`, e.g. `dotnet tool install --global wix --version 5.0.2`), `zip` or 7-Zip + Bash
  (Git Bash) for the portable stage script, and 7-Zip + Visual Studio C++ build tools
  (`vswhere`/`dumpbin`/`lib`) for `provision-libmpv.ps1`. These are not installed by repository
  scripts; the release workflow downloads pinned NSIS and installs pinned WiX/libmpv inputs.
- Windows target dependencies are already declared in Cargo manifests/lockfile (PR #22, #25,
  #41, #56); no new dependency is requested here.

### Runtime payload

- `lumina-player.exe` plus **`libmpv-2.dll` next to it** in the staged portable folder/install
  dir.
- Optional external tools, not bundled by this draft:
  - `ffmpeg.exe` on `PATH` or `[export] ffmpeg_path` for exports/contact sheets/embedded
    subtitle extraction/ffmpeg probe fast path.
  - `yt-dlp.exe` on `PATH` or `[network] ytdl_enabled = true` + `[network] ytdl_path` for
    streaming-site resolution.
  See [`packaging/windows/external-tools.md`](../packaging/windows/external-tools.md).
- Config/data live under `directories::BaseDirs` (typically `%APPDATA%\lumina-player\...`;
  verify the resolved path on the device), with `LUMINA_CONFIG_DIR` / `LUMINA_DATA_DIR`
  overrides for tests and portable setups.
- Include project `LICENSE` and `NOTICE` (and upstream libmpv/codec notices when distributing the
  DLL). No code signing key or secret is referenced by any script.

## Verification checklist

> This checklist records previous merged work plus this packaging/release-skeleton PR. Checked
> items below were verified on Linux/hosted runners as noted; Windows runner/device items remain
> unchecked and **UNVERIFIED**.

### Linux-verifiable and hosted CI (verified for merged work)

- [x] Pure-logic suites compile and run on Linux (and in `cargo test --workspace --locked`):
  - `crates/lumina-platform/tests/windows_named_pipe_ipc.rs` — JSON `OK`/`ERR` framing,
    launch-flag rejection message parity, `LUMINA_NO_IPC`, pipe naming/`LUMINA_PIPE` validation,
    bounded line handling and connect/probe/bind error classification.
  - `crates/lumina-platform/tests/windows_power_inhibit_logic.rs` — inhibit flags/state
    transitions, power action labels/error mapping, always-on-top style/HWND/error helpers.
  - `crates/lumina-platform/tests/windows_tray_notify_logic.rs` — tray menu IDs/labels/tooltip
    limits/icon state diff, notification formatting/truncation and intentional balloon artwork
    omission.
  - `crates/lumina-platform/tests/windows_watcher_logic.rs` — debounce windows, case-insensitive
    Windows root mapping (including UNC/verbatim and trailing separators), hidden-path filtering
    and normalized event policy.
  - `crates/lumina-platform/tests/windows_smtc_logic.rs` — playback status/button mapping,
    metadata sanitization, timeline/rate clamping, significant-change detection and HRESULT
    classification.
- [x] `lumina-core` Windows file-URI tests (drive letter, UNC, percent-encoding, case-insensitive
  parser) and process-tree/helper tests run on Linux (PR #22).
- [x] Windows-only named-pipe integration suite
  `crates/lumina-platform/tests/windows_named_pipe_ipc_win.rs` (PR #29) is run by the hosted
  `windows-test` job; PR #63 checks confirm `Windows platform tests` passed on `windows-latest`.
  This covers bind/forward, `--enqueue`, launch-flag rejection, `LUMINA_NO_IPC`, concurrent
  clients/timeouts, protocol edge cases, shutdown and same-user default pipe behavior on a
  hosted runner; it is not multi-user/device validation.
- [x] Draft packaging/assets checks (PR #16): shell syntax for `stage-windows-portable.sh` and
  `generate-icon.sh`, XML well-formedness of the WiX manifest/source, icon container/frame checks
  and synthetic-PE smoke stage test (no downloads/signing).
- [x] Unsigned packaging/release-skeleton Linux checks (this PR): `bash -n` for
  `stage-windows-portable.sh`, `build-msi.sh`, `check-version-parity.sh` and `generate-icon.sh`;
  YAML parse of `.github/workflows/release-windows.yml`; XML parse of `lumina-player.wxs`;
  `packaging/windows/check-version-parity.sh` (Cargo/`.rc`/tag); preflight guard rejecting any
  `RT_MANIFEST` resource in `lumina-player.rc` (duplicate manifest regression);
  synthetic-PE smoke stage test of the portable zip (temporary dir, no downloads/signing) and
  ZIP structure/PE checks; pinned shinchiro archive SHA-256/layout inspection and NSIS zip
  SHA-256 verification on Linux. During PR #78 validation the release workflow ran green on
  hosted `windows-latest` via a temporary `pull_request` trigger (removed before merge) at
  validation commit `52fbf24`; real Windows 10/11 device/runtime behavior remains UNVERIFIED.
- [x] Repository gates: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --
  -D warnings`, workspace tests on Linux (`Format, lint and test`) and `cargo-deny` (advisories,
  bans, sources) on PRs.
- [x] Repo-scope checks for this PR: `git diff --name-only origin/main...HEAD` shows only
  `packaging/windows/**`, `assets/windows/**` (including the duplicate-manifest fix in
  `lumina-player.rc` and deletion of the draft `lumina-player.manifest`),
  `.github/workflows/release-windows.yml` and `docs/WINDOWS.md`; `git diff --check` clean;
  relative links in this file resolve; no Rust files or root manifests/lockfile changed.

### Windows runner/device-only (hosted-runner build/packaging ran on PR #78; device/runtime NOT yet run — treat as UNVERIFIED)

#### Build, link and resources

- [ ] `cargo build --release --locked -p lumina-app --bin lumina-player` on Windows with a
      provisioned libmpv import library; `dumpbin /dependents` / `llvm-objdump -p` shows the
      expected `libmpv-2.dll` import and the DLL search path finds it next to the executable.
      (The hosted `windows-latest` `release-windows.yml` job built and linked the release
      executable with the provisioned `mpv.lib` on PR #78; `dumpbin` inspection, DLL loading and
      real Windows 10/11 device behavior remain UNVERIFIED.)
- [x] `release-windows.yml` on a hosted `windows-latest` runner (PR #78 validation used a
      temporary `pull_request` trigger, removed before merge; validation commit `52fbf24`):
      NSIS/WiX/libmpv provisioning, release build,
      portable zip/NSIS/MSI builds, artifact magic/layout checks, `SHA256SUMS` and artifact
      upload all passed. The `workflow_dispatch`/`v*` tag trigger paths and real Windows 10/11
      device runtime/install behavior remain UNVERIFIED.
- [ ] Resource compilation via `build.rs`/`embed-resource` (`rc.exe` or `llvm-rc`): embedded
      icon/version present and exactly one GPUI application manifest (`mt.exe
      -inputresource:lumina-player.exe;#1`, Explorer Properties/Resource Hacker). Verify
      PerMonitorV2/DPI, `supportedOS` and `asInvoker` from the GPUI manifest; confirm the
      executable links without a duplicate `MANIFEST` resource (`CVT1100`/`LNK1123`). Note that the
      removed draft manifest's `longPathAware`, UTF-8 `activeCodePage` and root `assemblyIdentity`
      are not embedded unless GPUI's manifest is customized upstream. Confirm release double-click
      shows no console window while debug builds keep the console and CLI diagnostics.
- [ ] Clean-VM portable zip smoke test (`stage-windows-portable.sh`): staged
      `Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}` and zip layout; window
      opens, local media plays via the software renderer with `hwdec=auto-safe`, config/db
      actions work, no missing-DLL dialog; paths with spaces/non-ASCII, long paths and
      drive-letter/UNC/verbatim arguments behave.
- [ ] NSIS installer (`makensis`, unsigned skeleton): per-user install without elevation, Start
      Menu shortcuts/icon, Add/Remove Programs metadata/DisplayIcon/Comments, uninstall removes
      files, shortcuts and HKCU keys; install/upgrade/uninstall in non-ASCII/space paths leaves no
      elevation prompt, leftover processes or files.
- [ ] MSI installer (WiX v5, unsigned skeleton): per-user install without elevation under
      `%LOCALAPPDATA%\Programs\Lumina Player`, Start Menu shortcuts/icon, Add/Remove Programs
      metadata/icon, major-upgrade behavior, repair/uninstall removes files, shortcuts and HKCU
      keys; non-ASCII/space install paths; confirm MSI does not require elevation or leave
      leftover processes/files.
- [ ] Unsigned distribution metadata: artifact filenames/branding identify builds as unsigned;
      no Authenticode signature is present; SmartScreen behavior is observed; no GitHub Release,
      Microsoft Store/MSIX or winget publication is implemented or verified.
- [ ] Optional tools: `ffmpeg.exe`/`yt-dlp.exe` detection and `[export] ffmpeg_path` /
      `[network] ytdl_path` overrides; clip export/GIF/WebP, contact sheet, embedded subtitle
      extraction, probe fast path, `libx264`/`libass` checks; yt-dlp resolution or explicit
      absence behavior.

#### Wired platform modules runtime

- [ ] Named-pipe single-instance end-to-end in the built app: second launch forwards and opens
      or `--enqueue` appends media, `--hwdec`/`--software-render` launch flags are rejected with
      the shared message, `LUMINA_NO_IPC` allows an independent instance, `LUMINA_PIPE` override
      works in both bare and `\\.\pipe\...` forms, and busy/protected/missing pipe errors surface
      clearly.
- [ ] Pipe DACL and multi-user/multi-session isolation: inspect `\\.\pipe\lumina-player-<SID>`
      (`D:P(A;;GA;;;<SID>)`, no broad Users/Authenticated Users/Everyone ACE,
      `PIPE_REJECT_REMOTE_CLIENTS`); second Windows user, RDP/fast-user-switch sessions, elevated
      vs non-elevated same user, `ERROR_ACCESS_DENIED` handling, AV/EDR/firewall policy,
      non-ASCII username fallback, sandbox/service contexts and pipe-squatting/namespace-quota
      behavior are recorded.
- [ ] Named-pipe stability: 100+ sequential secondary launches, 16-64+ concurrent bursts
      (including beyond the 64-client cap), stalled-client timeout, shutdown during active I/O,
      hard kill (`TerminateProcess`) followed by immediate relaunch/race without stale pipes or
      dual primaries, and a sustained idle ping run with bounded resources.
- [ ] SMTC/media keys: Windows Now Playing overlay, lock screen and hardware media keys; metadata,
      playback status, timeline and rate updates; button events map to play/pause/stop/next/
      previous; COM/STA attach on the UI thread and clean shutdown. SMTC artwork
      (`Storage_Streams`) is deferred/unverified.
- [ ] Tray and notifications: tray icon/menu/actions/tooltip/localized labels, Explorer restart
      re-add, `is_watcher_active`; track-change balloon notifications render via the hidden
      anchor icon with expected truncation and no artwork.
- [ ] Idle inhibit (`SetThreadExecutionState` active/release on the same UI thread), power
      suspend/lock screen from the sleep timer (clean non-fatal errors when rejected) and
      always-on-top (`WS_EX_TOPMOST` toggle preserving other ex-style bits).
- [ ] Library watcher end-to-end on Windows: recursive watch, ~1.5 s debounce, folder change
      events reaching the UI, hidden-file filtering, UNC/verbatim paths.
- [ ] Runtime path/URI and process-tree behavior: drive-letter/UNC/verbatim CLI/IPC arguments
      and `file:///C:/...` handling; Job Object termination of ffmpeg/yt-dlp descendants on
      cancel/timeout (and note the documented pre-snapshot detach caveat).
- [ ] Locale/font/audio-visualizer/UI extras: libmpv C numeric locale behavior
      (`configure_numeric_locale` is a non-Unix no-op), subtitle font selection
      (`detect_subtitle_font` currently returns the preferred font on non-Linux), audio
      visualizer (non-Unix `AnalysisControl` no-op stub), `rfd` file dialogs on Windows.

## Shared-change requests (history and remaining follow-ups)

Requests 1-5 were completed by merged Compass/Rudder PRs; no shared files are modified by this
docs PR.

| # | Request | Status |
| :--- | :--- | :--- |
| 1 | Cross-platform compile-check jobs in `.github/workflows/cross-platform.yml` | **Merged (PR #14).** `Windows compile check` and `macOS compile check` pass `cargo check --workspace --all-targets --locked`. Follow-up `windows-test` job merged in PR #63; `cargo-deny` quality gate merged in PR #37 (advisories fixed in PR #55). |
| 2 | Embed Windows resources and use the GUI subsystem (`crates/lumina-app/build.rs`, `Cargo.toml`, `main.rs`) | **Merged (PR #22).** `embed-resource` builds the `.rc`/icon and release builds use `windows_subsystem = "windows"`; GPUI's default `windows-manifest` feature supplies the single application manifest. PR #78 removed the duplicate `RT_MANIFEST` resource from `lumina-player.rc` (which caused `CVTRES` `CVT1100`/`LNK1123`) and the unused draft `lumina-player.manifest`. Resource rendering/version metadata remain unverified on Windows; `.rc` version parity (`0.1.0`) remains manual to bump but is now checked by `packaging/windows/check-version-parity.sh` in the Windows workflow; adding it to `.github/scripts/check-release-versions.sh` remains optional via Helm. |
| 3 | Fix Windows path/URI normalization (`lumina-core/src/playlist.rs`, `lumina-platform/src/lib.rs`) | **Merged (PR #22).** Drive-letter/UNC `file://` encoding/decoding, case-insensitive scheme and separator normalization, with pure tests. Runtime behavior on a device still to be validated. |
| 4 | Windows process-tree isolation/termination (`lumina-core/src/process.rs`) | **Merged (PR #22).** Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` + `TerminateJobObject`) plus ToolHelp descendant discovery and direct `TerminateProcess` fallback; `windows-sys` target dependency added. Runtime cleanup on Windows still to be validated; spawn-time Job assignment remains a possible future contract change. |
| 5 | Wire W3 named-pipe IPC and Windows target dependencies/modules | **Merged (PR #25 IPC wiring/re-export, PR #41 `windows` crate for SMTC, PR #56 expanded `windows-sys` features, PR #60 `PlatformBridge`/`main.rs` wiring for watcher, power, inhibit, always-on-top, tray, notifications and SMTC attach).** Phase A/B are done; Phase C device validation is pending. |

### Remaining requests/follow-ups (not yet implemented)

- **Windows device validation (Rudder/owner):** execute the unchecked Phase C checklist on real
  Windows 10/11 hosts and record results in `docs/WINDOWS.md`; fix any defects found.
- **Signed/published Windows release:** `.github/workflows/release-windows.yml` now provides the
  unsigned `workflow_dispatch`/`v*` skeleton (pinned NSIS/WiX/libmpv provisioning, portable
  zip/NSIS/MSI builds and workflow-artifact upload only). Authenticode signing, timestamping,
  certificate/secret wiring, GitHub Release asset publication, auto-update and winget/Store
  publishing remain deferred and require separate Helm/owner approval; the hosted `windows-latest`
  workflow build/packaging job passed on PR #78, while real Windows 10/11 device validation and
  the `workflow_dispatch`/`v*` trigger paths remain to be recorded.
- **MSI (WiX) installer:** unsigned WiX v5 per-user MSI source and `build-msi.sh` are added as a
  skeleton sharing the staged payload. Install/repair/upgrade/uninstall and enterprise/winget
  integration remain unvalidated; NSIS + portable zip remain the primary pilot formats (rationale
  in [`packaging/windows/README.md`](../packaging/windows/README.md)).
- **SMTC artwork:** deferred (`Storage_Streams` not implemented); Now Playing shows metadata and
  timeline only.
- **Shared-layer additions for Windows:** planned `renderer_windows.rs` WGL/ANGLE wiring and
  `D3d11va` capability; Windows audio-analysis/visualizer branch (currently Unix FIFO-only);
  C numeric locale handling (`configure_numeric_locale` no-op on non-Unix); subtitle font
  detection/fallback (`detect_subtitle_font` returns the preferred font on non-Linux); optional
  Windows version-parity extension in `.github/scripts/check-release-versions.sh`.

## Proposed next Windows task

Phase A and Phase B are already complete (PR #25/#56/#60 compile-check wiring and PR #63
`windows-test` job with passing PR checks). The next task is Phase C plus packaging validation:
run the manual Windows 10/11 device checklist above for named-pipe forwarding/isolation/stability
and every wired module (SMTC, tray/notifications, idle inhibit, power, always-on-top, watcher,
path/URI and process-tree behavior), plus repeat `release-windows.yml`'s steps on a real
Windows 10/11 device to validate runtime DLL loading, resource/manifest rendering, the unsigned
portable zip smoke test, NSIS and MSI install/upgrade/uninstall behavior and optional-tool
provisioning (the hosted `windows-latest` build/packaging job already ran green on PR #78); also
exercise the `workflow_dispatch`/`v*` trigger paths (the temporary PR validation trigger has been
removed). Record OS build/session/test commit and fix any defects found. After validation, request approval for Authenticode signing, GitHub Release
publication, store/winget distribution and the remaining follow-ups (SMTC artwork, audio
visualizer/locale/font handling and `renderer_windows.rs`).
