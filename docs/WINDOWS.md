# Windows platform

Status: **Phase 4 Windows pilot — platform modules merged and wired into the app; unsigned
Windows packaging/release skeleton merged in PR #78; P1, P2 and P3 manual verification checklists
added (PR #92, #107, #123); WGL/OpenGL renderer wiring/reporting and SMTC artwork/`art_url`
forwarding merged (PR #142, #143, #146); shared Windows parity fixes for locale/ACL/library
scan/notifier activation/capability honesty, the `HwDecMode::D3d11va` contract and named-pipe PCM
analysis landed (PR #129, #131, #132, #135, #137, #138, #140); Windows `platform_hwdec_capabilities`
now advertises `AutoSafe`/`D3d11va`/`Off` (PR #155); the single custom application manifest is
embedded via the vendored `embed-resource` patch (PR #158); spawn-time Windows Job Object
process-tree containment is merged (PR #159); gated WinRT toast artwork with
balloon/async-failure fallback is added in the notification-artwork PR. Baseline
`main` `0fd8d36` (2026-12-19). All Windows runtime/device behavior remains UNVERIFIED on a real
Windows 10/11 device.**

Automated verification covers compilation on a hosted Windows runner, the Linux pure-logic test
suites, and the hosted Windows integration/pure-logic tests. **All Windows runtime/device
behavior, libmpv build/link on a device, resource rendering, packaging/NSIS/MSI installation, the
`workflow_dispatch`/`v*`-triggered release workflow and release/signing steps remain UNVERIFIED on
a real Windows 10/11 device.** The Windows release workflow
(`.github/workflows/release-windows.yml`) is an unsigned skeleton gated to `workflow_dispatch`
and `v*` tag pushes; it uploads unsigned workflow artifacts only and does not create or update a
GitHub Release. Signing, certificate/store publishing and winget are deferred.

Open/blocked items are listed under **Shared-change requests** below: Windows
packaging/version-parity reach into shared PR CI, Beacon refresh of
`docs/VERIFICATION.md`/`docs/PARITY.md`, unpackaged toast AUMID/shortcut and COM-activator
registration in packaging, and optional broader Windows CI coverage. Do not claim them done.

## Merged work map

| PR | Change |
| :--- | :--- |
| #14 | `Cross-platform compile` workflow: `Windows compile check` (`windows-latest` `cargo check --workspace --all-targets --locked`) and `macOS compile check`. |
| #16 | Packaging/assets foundation: `assets/windows/**`, `packaging/windows/**`, `docs/WINDOWS.md`. |
| #22 | Embedded Windows resources/GUI subsystem (`crates/lumina-app/build.rs`, `windows_subsystem`), Windows file-URI normalization and process-tree termination (`lumina-core`). |
| #24, #25, #29 | W3 named-pipe single-instance IPC transport, `lumina-platform` wiring/re-exports, pure-logic tests and Windows-only integration tests. |
| #34 | Power (`SetSuspendState`/`LockWorkStation`), idle inhibit (`SetThreadExecutionState`) and always-on-top modules. |
| #35 | Windows library folder watcher (`notify`). |
| #40 | Tray icon/menu service and balloon notifications (`Shell_NotifyIconW`). |
| #41, #56 | Windows target dependencies: `windows 0.61` for SMTC, expanded `windows-sys 0.61.2` features for IPC/power/tray/notify/always-on-top. |
| #44 | SMTC media-controls provider and pure logic. |
| #60 | `PlatformBridge` and `lumina-app` wiring for IPC, watcher, power, idle inhibit, always-on-top, tray, notifications and SMTC `attach_window`. |
| #63 | `windows-test` job (`Windows platform tests`, `cargo test -p lumina-platform --tests --locked` on `windows-latest`). |
| #78 | Unsigned Windows packaging/release skeleton: portable zip + NSIS + WiX MSI, `check-version-parity.sh`, `provision-libmpv.ps1`, `release-windows.yml`; removed the duplicate `RT_MANIFEST` resource and unused draft manifest; hosted `windows-latest` build/packaging validation passed. |
| #92, #107 | Windows P1/P2 manual verification checklists and pure-logic acceptance tests under `crates/lumina-platform/tests/windows_*.rs`. |
| #123 | Rudder P3 parity fixes: `app_icon.rs` + tray/notify app icon/TaskbarCreated/click-to-raise plumbing, watcher hidden/system attributes, SMTC media type/seek/rate/shuffle/repeat handlers, P3 acceptance checklist. |
| #127 | Rudder `windows/window_visibility.rs` (`SW_HIDE`/`SW_RESTORE`/`SW_SHOW` + foreground helper) and pure logic/tests. |
| #129 | Chord shared Windows engine parity: GDI subtitle font enumeration/fallback, renderer/PCM hooks and honest software-renderer capabilities (GPU-only features omitted under `SwRenderer`). |
| #131 | Compass shared Windows parity: Windows UI-language probe for `Language::System`, numeric CRT `LC_NUMERIC=C`, owner-only DACL config/yt-dlp temp files, tolerant library scan hidden/system/root errors, media-kind forwarding, notifier-sender wiring, and Windows `windows` crate features `Data_Xml_Dom`/`Storage_Streams`/`UI_Notifications`. |
| #132 | Prism shared UI parity: Windows tray true hide/restore/`Raise` wiring and capability-honest menu/settings/shortcut gating. |
| #135 | Anchor Windows named-pipe PCM analysis worker (`analysis.rs`), replacing the earlier non-Unix no-op worker. |
| #136 | Rudder WGL/OpenGL renderer module (`renderer_windows.rs`) and SMTC artwork sanitization/`SetThumbnail` support. |
| #137 | Chord enables Windows PCM analysis backend availability (`pcm_analysis_backend_available`) so the visualizer capability is advertised on GPU renderers. |
| #138 | Beacon extends `windows-test` with fmt, targeted Clippy, Windows-clean `lumina-core` lib tests (eight documented Unix/path/permission skips) and `app_paths`/`platform_capabilities`/`shared_contracts_models` integration targets. |
| #140 | Compass adds shared `HwDecMode::D3d11va` contract and GPU-only capability honesty (GPU features require GPU compositing; visualizer also requires PCM analysis). |
| #142 | Compass forwards shared `PlatformBridge::update` Windows `art_url` to `SmtcService::update_with_media_type_and_artwork`. |
| #143 | Chord wires `renderer_windows.rs` (`Renderer::Windows` and `create_renderer` Windows arm respecting `force_software_renderer` with `SwRenderer` fallback) and adds GPU `RendererKind::WglPbo`. |
| #146 | Rudder reports `RendererKind::WglPbo` from `renderer_windows.rs` and refreshes renderer docs. |
| #152 | Beacon/shared docs pass that refreshed `docs/WINDOWS.md` ownership rows (Prism/Chord/Beacon ownership, Rudder landed paths). |
| #155 | Chord: Windows `platform_hwdec_capabilities()` advertises `AutoSafe`/`D3d11va` (`hwdec=d3d11va-copy` copy-back)/`Off` via target-independent platform enum and unit tests; copy-back remains valid with WGL/PBO or `SwRenderer`; hardware decode runtime unverified. |
| #158 | Compass: embeds a single custom application manifest (`crates/lumina-app/lumina-player-manifest.rc` + `lumina-player.manifest.xml`) with vendored `embed-resource` patch suppressing GPUI's bundled manifest link; manifest includes `longPathAware`, UTF-8 `activeCodePage`, root `assemblyIdentity`, `asInvoker`, PerMonitorV2/SegmentHeap/Common-Controls v6 plus host static guard tests; `assets/windows/lumina-player.rc` still carries icon/`VERSIONINFO` only. |
| #159 | Compass: spawns isolated Windows child processes suspended, assigns them to a kill-on-close Job Object before resuming, and terminates the spawn-time job first with a kill-time ToolHelp snapshot fallback (removes the pre-snapshot descendant-detach race); Windows runtime containment remains device-unverified. |
| Notification-artwork PR | Rudder gated WinRT toast artwork path (only when COM initialized and Start Menu shortcut confirms `TOAST_APP_ID` registration; synchronous failure and async `ToastNotification::Failed` schedule balloon fallback; default/unregistered builds use balloons directly), capability-honest `ARTWORK_PATH_SUPPORTED = false`/`TOAST_ARTWORK_XML_SUPPORTED = true`, stale notify/SMTC/asset comment fixes and full `docs/WINDOWS.md` state/limitations refresh. |

## Current Windows state (verified from the Linux checkout)

### Build and CI

- **Compile checks:** `.github/workflows/cross-platform.yml` (`Cross-platform compile`) runs
  `Windows compile check` on `windows-latest` with
  `cargo check --workspace --all-targets --locked` (30-minute timeout) alongside `macOS compile
  check` on `macos-15`. It compiles `lumina-backend-mpv/src/renderer_windows.rs`, Windows
  `lumina-platform` modules/tests (including the WinRT toast path) and all Windows-target code
  without linking a libmpv executable. It is compile-only: no libmpv link and no Windows runtime
  execution.
- **Windows tests:** the `windows-test` job in `cross-platform.yml` (`Windows platform tests`) on
  `windows-latest` (30-minute timeout) runs `cargo fmt --all -- --check`, targeted Clippy
  (`cargo clippy -p lumina-core --lib`, `-p lumina-mobile-core --all-targets`, and
  `-p lumina-ui --lib --no-deps`, all `--locked -- -D warnings`), Windows-clean `lumina-core` lib
  tests (with the eight pre-existing path/permission/ffmpeg tests explicitly skipped in the
  workflow), `cargo test -p lumina-core --locked --test app_paths --test platform_capabilities
  --test shared_contracts_models`, `cargo test -p lumina-platform --tests --locked` (including the
  Windows-only named-pipe IPC suite and all Linux-runnable pure-logic suites) and
  `cargo test -p lumina-mobile-core --locked`. It does not run `lumina-backend-mpv` unit tests;
  that and full workspace Clippy remain CI follow-ups (see shared-layer requests).
- **Quality gates:** `.github/workflows/quality.yml` runs `cargo-deny` (advisories, bans,
  sources); `CI` (`Format, lint and test`) runs fmt, clippy, desktop metadata checks, version
  parity and workspace tests on Ubuntu. Neither gate compiles or links Windows-only native code.
- **Packaging/assets:** `assets/windows/**` (`.rc`, `.ico`, icon generator) and
  `packaging/windows/**` (portable stage script, NSIS/NSIS-compatible per-user installer, WiX
  MSI source, provisioning/version-parity scripts) are merged. The unsigned release skeleton
  merged in PR #78 adds `.github/workflows/release-windows.yml`. PR #158 now embeds a single
  custom application manifest alongside the icon/`VERSIONINFO` (see below); host static manifest
  guards (`crates/lumina-app/tests/windows_manifest_guard.rs`) and `build.rs` version checks cover
  one `RT_MANIFEST` ID 1 and workspace version parity. Rendered resource/manifest inspection,
  version metadata inspection, a full release link with the custom manifest and
  installer/portable/MSI behavior on a real Windows 10/11 device remain **UNVERIFIED**.
- **Dependencies (Compass-owned manifests; no new dependency in the notification-artwork PR):**
  - `lumina-platform`: target dependencies `notify`, `raw-window-handle`, `windows-sys 0.61.2`
    (`Win32_Foundation`, `Win32_Graphics_Gdi`, `Win32_Security`,
    `Win32_Security_Authorization`, `Win32_Storage_FileSystem`, `Win32_System_IO`,
    `Win32_System_LibraryLoader`, `Win32_System_Pipes`, `Win32_System_Power`,
    `Win32_System_Shutdown`, `Win32_System_Threading`, `Win32_UI_Shell`,
    `Win32_UI_WindowsAndMessaging`) and `windows 0.61` (`Data_Xml_Dom`, `Media`,
    `Storage_Streams`, `UI_Notifications`, `Win32_System_WinRT`, `Win32_System_Com`,
    `Win32_Foundation`). The `UI_Notifications` and `Data_Xml_Dom` features (enabled by Compass
    PR #131) power the WinRT toast path, and the toast-gating shortcut property-store probe uses
    existing `Win32_UI_Shell`/`Win32_System_Com` bindings plus local raw Shell/OLE FFI; no Windows
    App SDK, new crate or new manifest feature is required.
  - `lumina-core`: Windows `windows-sys 0.61.2` features for Job Object/ToolHelp/threading,
    file/ACL hardening and the Windows UI locale probe (PR #22/#131).
- **Cross-platform gating:** `lumina-backend-mpv` gates EGL/GL dependencies and `renderer_egl`
  to Linux desktop, and declares Rudder-owned `renderer_windows` (WGL/OpenGL FBO + double PBO)
  under `#[cfg(target_os = "windows")]`; other targets use the shared software renderer
  (`renderer_sw.rs`, `MPV_RENDER_API_TYPE_SW`). On non-Linux targets `lumina-app` selects
  `gpui_platform` without Wayland/X11 features. On Windows `create_renderer` selects
  `WindowsRenderer` with `RendererKind::WglPbo` (`is_gpu() == true`) by default unless
  `config.force_software_renderer` (`LUMINA_RENDERER=sw`) is set or WGL/GL context setup fails,
  in which case it falls back to `SwRenderer` + `hwdec=auto-safe`. WGL/GPU runtime and
  GPU-dependent behavior (GLSL shaders, deband, motion interpolation, HDR/tone-mapping
  presentation) are wired in code but remain device-**UNVERIFIED**; under the `SwRenderer`
  fallback `EngineFeatureAvailability::for_renderer(RendererKind::Software)` omits GPU-only
  features (`GlslShaders`, `Deband`, `Interpolation`, `ToneMapping`) and the visualizer, and the
  UI capability gating (PR #132) hides/disables those controls. Under a GPU renderer those
  features are advertised again and their actual output remains device-**UNVERIFIED**.
  - **Audio visualizer:** the Windows named-pipe PCM analysis worker landed in PR #135 and its
    availability hook in PR #137; `pcm_analysis_backend_available()` is true on
    `cfg(any(unix, windows))`, so `BackendFeature::Visualizer` is advertised only when the
    renderer is GPU and the analysis backend is available. The Windows named-pipe runtime path
    is compile-checked and covered by Windows-target source logic, but actual spectrum/waveform
    rendering on Windows remains **UNVERIFIED**.
  - **Hwdec:** `HwDecMode::D3d11va` (`d3d11va-copy` mpv value, badge `D3D11`, aliases and GPU-only
    capability handling) landed in the shared contract in PR #140, and PR #155 makes the Windows
    `hwdec_capabilities_for_platform`/`platform_hwdec_capabilities` arm advertise
    `AutoSafe`/`D3d11va`/`Off`. D3D11VA is declared from the Windows decoder family without a
    runtime probe; every advertised explicit mode is copy-back and valid with either WGL/PBO or
    `SwRenderer`. Actual hardware decode/fallback behavior on Windows 10/11 remains
    **UNVERIFIED**.
  - **Locale/font:** `lumina-app/src/main.rs` implements Windows CRT `setlocale(LC_NUMERIC, "C")`
    (PR #131); `Language::System` probes `GetUserDefaultUILanguage` (with
    `GetUserDefaultLocaleName` fallback and POSIX env override) (PR #131); `detect_subtitle_font`
    enumerates installed GDI font families and falls back to the Windows CJK list/system UI font
    (PR #129). Their runtime behavior on a Windows device remains **UNVERIFIED**.
- **libmpv linking:** `libmpv2-sys 4.0.1` uses pregenerated bindings and emits
  `cargo:rustc-link-lib=mpv` with no pkg-config/header probe, so Windows linking needs a
  provisioned import library (`mpv.lib` / `libmpv.dll.a`) and a runtime `libmpv-2.dll` next to
  the executable (see
  [`packaging/windows/libmpv-provisioning.md`](../packaging/windows/libmpv-provisioning.md)).
  The release workflow provisions the pinned shinchiro dev archive via
  `packaging/windows/provision-libmpv.ps1`; compile/test CI jobs still do not link a release
  executable with libmpv. PR #78 ran the release workflow on the hosted `windows-latest` runner,
  where `provision-libmpv.ps1` generated `mpv.lib` and the release executable linked
  successfully against it; `dumpbin` inspection and DLL loading/runtime behavior on a real
  Windows 10/11 device remain **UNVERIFIED**.
- **Release pipeline:** the unsigned skeleton in `.github/workflows/release-windows.yml` exists
  with preflight version checks, pinned NSIS 3.13/WiX CLI 5.0.2/libmpv archive inputs, portable
  zip + NSIS + MSI builds and artifact upload. Its release trigger gates are `workflow_dispatch`
  or `v*` tag pushes; it uses read-only permissions, creates/updates no GitHub Release and uses
  no secrets or signing, and no signing/winget/store manifest exists.
  `packaging/windows/check-version-parity.sh` checks Cargo/`.rc`/tag parity; the shared
  `.github/scripts/check-release-versions.sh` has not been extended for the Windows `.rc`/tag
  check (open shared request) and the packaging workflow is not run on PR CI (also open). PR #78
  validation temporarily enabled a `pull_request` trigger (removed before merge); at validation
  commit `52fbf24` it ran `preflight` and `windows` green on hosted `windows-latest`: provisioning,
  release build/link, portable zip, NSIS and MSI builds, artifact checks and upload passed. Real
  Windows 10/11 device runtime/install behavior remains **UNVERIFIED**.

### Platform and application code (wired on `main`)

- **`crates/lumina-platform/src/lib.rs`:** declares `#[cfg(target_os = "windows")] pub mod
  windows;`. `PlatformBridge` holds Windows inhibitor, watcher, tray, notifier and SMTC state.
  `start_with_channel` starts the inhibitor, watcher, tray and notifier (notifier started with
  `start_with_commands(sender.clone())` since PR #131, so balloon click-to-raise sends
  `PlatformCommand::Raise`); `attach_window` initializes SMTC on the first window handle;
  `update` drives inhibition, tray state and SMTC with the forwarded media kind and cover-art
  `art_url` (PR #131/#142); `shutdown` tears all services down. Linux/macOS behavior is
  unchanged.
- **`crates/lumina-platform/src/ipc.rs`:** Windows targets re-export `IpcServer`, `is_running`
  and `send_request` from `crate::windows::ipc`; other non-Unix/non-Windows targets keep the
  protocol-types-only stub. `lumina-app/src/main.rs` already uses the shared
  `IpcServer`/`ipc::send_request` calls, `LUMINA_NO_IPC` and launch-flag rejection, so Windows
  single-instance forwarding is now active in code.
- **`crates/lumina-platform/src/power.rs`:** Windows targets delegate `suspend`, `lock_screen`,
  `suspend_blocking` and `lock_screen_blocking` to `crate::windows::power`.
- **`set_always_on_top`:** the Windows arm accepts
  `raw_window_handle::HasWindowHandle + HasDisplayHandle`, extracts the Win32 `HWND` and calls
  `windows::always_on_top::set_always_on_top_hwnd`. Linux/macOS arms are unchanged.
- **`crates/lumina-app/src/main.rs`:** declares
  `#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]` so release
  builds are GUI subsystem while debug builds keep the console; configures numeric locale with
  `setlocale(LC_NUMERIC, c"C")` on Unix and the Windows CRT on Windows; inside the `open_window`
  closure it calls `platform.attach_window(&*window)` so SMTC attaches to the live Win32 window.
- **Resource embedding and single application manifest (PR #158):** `crates/lumina-app/build.rs`
  compiles Rudder-owned `assets/windows/lumina-player.rc` (application icon + `VERSIONINFO` only;
  no `RT_MANIFEST`) through `embed-resource`, and separately compiles Compass-owned
  `crates/lumina-app/lumina-player-manifest.rc` referencing
  `crates/lumina-app/lumina-player.manifest.xml`. PR #158 vendors a minimal `embed-resource`
  3.0.12 patch under `vendor/embed-resource` (configured by `.cargo/config.toml`
  `EMBED_RESOURCE_SKIP_LINK_PACKAGES=gpui`) so GPUI 0.3.0's bundled `RT_MANIFEST` link is
  suppressed and the custom manifest is the executable's single type-24 ID-1 resource, avoiding
  duplicate `MANIFEST` failure (`CVTRES` `CVT1100` / `LNK1123`). Do **not** add an `RT_MANIFEST`
  resource to `assets/windows/lumina-player.rc`; the custom manifest carries `asInvoker`, Windows
  10 `supportedOS`, PerMonitorV2 (with legacy `true/pm`), `SegmentHeap`, `longPathAware=true`,
  UTF-8 `activeCodePage`, the root `assemblyIdentity`
  (`type="win32" name="io.github.ethanffu.LuminaPlayer" version="<workspace version>.0"
  processorArchitecture="*"`) and Common-Controls v6. `build.rs` asserts the manifest version
  matches the workspace version, and host static tests in
  `crates/lumina-app/tests/windows_manifest_guard.rs` guard the manifest content and single
  `RT_MANIFEST` setup. Actual `rc.exe`/release linking with the custom manifest, `mt.exe`
  inspection and rendering of long paths/UTF-8 active code page/assembly identity/DPI/version
  metadata on a real Windows 10/11 device remain **UNVERIFIED**.
- **Shared Windows fixes merged in PR #22/#131:** `lumina-core/src/playlist.rs` and
  `lumina-platform::source_from_arg` handle Windows drive/UNC `file://` URIs;
  `lumina-core/src/process.rs` spawns isolated Windows child processes suspended, assigns them
  to a kill-on-close Job Object before resuming, and terminates that spawn-time job first with a
  kill-time ToolHelp snapshot/`TerminateProcess` fallback (PR #159 removes the earlier
  pre-snapshot descendant-detach race); `lumina-core/src/windows_acl.rs` creates
  config/yt-dlp temp files with an owner-only protected DACL (falling back to inherited
  permissions with a warning on volumes without ACL support); `config.rs` probes the Windows UI
  language; `library.rs` tolerates inaccessible child entries and skips hidden/system entries on
  Windows (root errors still surface); `main.rs` sets the C numeric locale on Windows CRT.
  All of these remain compile/host-test verified only until validated on a Windows 10/11 device.
- **Notifications (notification-artwork PR follow-up):** Windows track-change notifications use
  the hidden-anchor `Shell_NotifyIconW` `NIF_INFO` balloon path by default. A WinRT ToastGeneric
  toast (`Windows.UI.Notifications`) is attempted only when the worker COM STA initialized and a
  Start Menu shortcut in the per-user or all-users Programs folder confirms
  `System.AppUserModel.ID == TOAST_APP_ID` (`io.github.ethanffu.luminaplayer`) through a raw Shell
  property-store lookup using existing `shell32`/`ole32` bindings (no new crate feature). This
  gating prevents an unpackaged/unregistered build from having Windows silently suppress a toast
  while skipping the balloon metadata/click-to-raise path. The current NSIS/MSI/portable
  packaging does not set that shortcut AUMID or register a `ToastActivatorCLSID` COM local
  server, so default/portable builds use balloons directly; when a registered shortcut allows a
  toast attempt, ToastGeneric XML embeds valid artwork paths as percent-encoded `file://` URIs
  (`appLogoOverride`) and XML-escapes title/body. Synchronous COM/notifier/creation/XML/`Show`
  failures and an asynchronous `ToastNotification::Failed` event schedule a balloon fallback for
  the same notification (preserving its metadata and balloon click-to-raise); stale failures
  from a replaced toast are ignored. `PlatformBridge` starts the notifier with
  `start_with_commands` (PR #131), so balloon click-to-raise sends `PlatformCommand::Raise`;
  the toast path also registers an in-process `Activated` handler for `Raise` best-effort, while
  cold toast activation still needs COM `ToastActivatorCLSID` registration. Capability honesty:
  `ARTWORK_PATH_SUPPORTED = false` for the delivered default path (balloons have no artwork),
  `BALLOON_ARTWORK_PATH_SUPPORTED = false`, and `TOAST_ARTWORK_XML_SUPPORTED = true` only for the
  toast XML builder. Actual toast/artwork/async-failure/activation display on Windows 10/11
  remains **UNVERIFIED**.
- **Still device-limited / unverified specifics:**
  - All GUI/GPUI rendering, `rfd` native dialogs, libmpv DLL loading/playback, WGL/OpenGL
    output/fallback, hardware decoding, HDR/tone-mapping presentation, GLSL/deband/interpolation
    output under the WGL renderer, SMTC overlay/lock-screen/media-key behavior, tray/menu/balloon/
    toast behavior, Explorer restart recovery, named-pipe IPC/ACL/multi-user behavior, Job Object
    process-tree cleanup, library watcher/scan behavior, ACL/DACL behavior on real volumes
    (including FAT/exFAT fallback), numeric locale/font fallback on a real host, and packaging
    install/upgrade/uninstall remain **UNVERIFIED** on a Windows 10/11 device.
  - `lumina-backend-mpv/src/analysis.rs` now has a Windows byte-mode named-pipe PCM worker
    (`cfg(windows)`) with the same control surface as the Unix FIFO; remaining targets still
    compile the inert no-op worker. `pcm_analysis_backend_available()` reports true on
    `cfg(any(unix, windows))`, and the engine's capability report requires a GPU renderer *and*
    the PCM backend for `BackendFeature::Visualizer`. The Windows named-pipe runtime path and
    visualizer output remain **UNVERIFIED** on a device.
  - `lumina-backend-mpv/src/renderer_windows.rs` WGL/OpenGL FBO + double-PBO is wired and reports
    `RendererKind::WglPbo` (PR #143/#146); `create_renderer` selects it by default with
    `SwRenderer` fallback. Hosted Windows compile checks compile the module and unit tests, but
    GPU rendering/WGL context behavior, fallback behavior and device output remain **UNVERIFIED**.
    `HwDecMode::D3d11va` is advertised on Windows alongside `AutoSafe`/`Off` as copy-back
    `hwdec=d3d11va-copy` (shared contract PR #140, Windows capability arm PR #155); actual
    hardware decode/fallback behavior remains **UNVERIFIED**.
  - `analysis.rs` at the shared engine level is Anchor-owned; `renderer_windows.rs` is
    Rudder-owned and already wired in PR #143/#146.

### Implemented Windows modules (`crates/lumina-platform/src/windows/**`)

All modules are declared in `windows/mod.rs`; each has a `*_logic.rs` file with std-only helpers
compiled on Linux via `#[path]` in integration tests (and recompiled/run on Windows by
`windows-test`).

| Module (PR) | Implementation and test coverage |
| :--- | :--- |
| `ipc` / `ipc_logic` (#24, wired #25, tests #29) | Named-pipe transport: `IpcServer::{bind, bind_with_handler, bind_at, requests, pipe_name, shutdown}`, `is_running{,_at}`, `send_request{,_to}`, `pipe_name`, `RequestHandler`. Per-user pipe `\\.\pipe\lumina-player-<SID>` (fallback identity encoding and FNV-1a over-length fallback), `LUMINA_PIPE` override, `LUMINA_NO_IPC`, owner-only DACL `D:P(A;;GA;;;<SID>)`, `FILE_FLAG_FIRST_PIPE_INSTANCE`, byte-mode overlapped I/O, 1500 ms per-client timeout, 64-client cap, `PIPE_REJECT_REMOTE_CLIENTS`, busy/stale probe classification and defensive launch-flag rejection. Pure logic in `ipc_logic.rs` (`tests/windows_named_pipe_ipc.rs`); Windows integration suite `tests/windows_named_pipe_ipc_win.rs`. |
| `inhibit` / `inhibit_logic` (#34) | `Inhibitor::{start, set_active, is_active, shutdown}` using `SetThreadExecutionState` with `ES_CONTINUOUS \| ES_SYSTEM_REQUIRED \| ES_DISPLAY_REQUIRED` while active and `ES_CONTINUOUS` on release; thread-affine and idempotent. Pure logic tested by `tests/windows_power_inhibit_logic.rs`. |
| `power` / `power_logic` (#34) | `suspend_blocking` via `SetSuspendState(false, false, false)` and `lock_screen_blocking` via `LockWorkStation`; returns clean non-fatal `PlatformError::Other` on failure with Win32 error classification. Pure logic tested by `tests/windows_power_inhibit_logic.rs`. |
| `always_on_top` / `always_on_top_logic` (#34) | `set_always_on_top_hwnd(hwnd, enabled)` toggles `WS_EX_TOPMOST` while preserving other extended-style bits (`Get/SetWindowLongPtrW`) and updates z-order with `SetWindowPos` (`SWP_NOSIZE \| SWP_NOMOVE \| SWP_NOACTIVATE \| SWP_NOOWNERZORDER`); rejects null HWND. Pure logic tested by `tests/windows_power_inhibit_logic.rs`. |
| `app_icon` (P3) | `AppIcon::load()` prefers the embedded `1 ICON` resource (`LoadIconW(module, 1)`), then `ExtractIconW` from the running executable, then shared `IDI_APPLICATION`; tracks ownership so only extracted handles are destroyed via `DestroyIcon` on drop (shared resource/system icons are never destroyed). `AppIconSource` exposes the chosen source for debug logging. |
| `window_visibility` / `window_visibility_logic` (#127) | `set_window_visible<W: raw_window_handle::HasWindowHandle>(window, visible) -> Result<(), String>` resolves the `RawWindowHandle::Win32` HWND, validates it with `IsWindow`, and calls `ShowWindow`: `SW_HIDE` when hiding, or `SW_RESTORE` for an iconic window / `SW_SHOW` otherwise followed by best-effort `SetForegroundWindow` when showing. `ShowWindow`'s zero return is not treated as an error; null/non-Win32/non-window handles return clean errors. Pure command-selection/HWND/error logic tested by `tests/windows_window_visibility_logic.rs`; a Windows-only unit test covers rejected handles. Real device tray hide/restore/foreground behavior remains UNVERIFIED. |
| `tray` / `tray_logic` (#40, P3) | `TrayService::{start, update, is_watcher_active, shutdown}` on a dedicated hidden top-level window thread (created without `WS_VISIBLE`, never shown, and not an `HWND_MESSAGE` message-only window so Explorer broadcasts reach it) using `Shell_NotifyIconW`; menu actions Show/Hide, Play/Pause, Next, Previous and Quit map to `PlatformCommand`; localized tooltip/menu labels. Loads the app icon through `app_icon::AppIcon`, registers `RegisterWindowMessageW("TaskbarCreated")` and re-adds the icon with the latest/last state when the broadcast arrives (Explorer-restart recovery remains device-UNVERIFIED), and falls back to `NIM_ADD` when `NIM_MODIFY` fails. Pure message-dispatch/menu/icon logic tested by `tests/windows_tray_notify_logic.rs`. |
| `notify` / `notify_logic` (#40, P3, plus notification-artwork PR) | `DesktopNotifier::{start, start_with_commands, notify, shutdown}` uses hidden-anchor `Shell_NotifyIconW` balloons (`NIF_INFO`) by default, preserving Win32 title/body truncation and click-to-raise (`NIN_BALLOONUSERCLICK` / `WM_LBUTTONUP` → `PlatformCommand::Raise`); balloon click-to-raise is wired via `start_with_commands` from `PlatformBridge` (PR #131). A WinRT toast is attempted only when COM STA initialization succeeds and a Start Menu shortcut (per-user/all-users Programs) confirms `System.AppUserModel.ID == TOAST_APP_ID` via raw Shell property-store lookup (no new feature); on a registered path, ToastGeneric XML from pure `notify_logic::toast_xml` embeds artwork as percent-encoded `file://` `appLogoOverride` and XML-escapes title/body, and synchronous creation/XML/`Show` errors or async `ToastNotification::Failed` schedule balloon fallback for the same notification (stale replaced-toast failures ignored). Current packaging does not register the shortcut AUMID/TOAST activator, so unpackaged/portable default uses balloons directly. Capability honesty: `ARTWORK_PATH_SUPPORTED = false` (delivered default path / fallback balloons have no artwork), `BALLOON_ARTWORK_PATH_SUPPORTED = false`, `TOAST_ARTWORK_XML_SUPPORTED = true` only for the toast XML builder. Pure formatting/truncation/toast-XML/artwork-URI/toast-gating/failure-fallback/click/dispatch logic tested by `tests/windows_tray_notify_logic.rs`; device runtime remains UNVERIFIED. |
| `watcher` / `watcher_logic` (#35, P3) | `LibraryWatcher::{start, start_with_debounce, set_folders, shutdown}` using the `notify` crate recursive Windows watcher with a ~1.5 s debounce; emits `PlatformCommand::LibraryFolderChanged`. Resolves `MetadataExt::file_attributes` for event paths and their ancestors below the watched root and ignores `FILE_ATTRIBUTE_HIDDEN \| FILE_ATTRIBUTE_SYSTEM` entries (in addition to dot-prefixed components); injectable via `record_event_changes_with_attributes`/`WatchPathInfo`. Pure logic covers debounce, case-insensitive Windows root containment (including UNC/verbatim paths), hidden attributes/paths and event normalization (`tests/windows_watcher_logic.rs`); a Windows-only unit test in `watcher.rs` covers hidden/system ancestor directories and watched-root exclusion. Production runtime behavior remains device-UNVERIFIED on Windows when writing to real watched folders. |
| `smtc` / `smtc_logic` (#44, P3) | `SmtcService::{start(hwnd, sender), update, update_with_media_type, update_with_media_type_and_artwork, shutdown}` obtains controls via `CLSID_SystemMediaTransportControlsInterop::GetForWindow` on a COM STA, updates metadata/playback status/timeline/rate/artwork only on significant changes, maps hardware/UI buttons (Play, Pause, Stop, Next, Previous) to `PlatformCommand`, and reports non-fatal classified errors. Also forwards `PlaybackPositionChangeRequested` → `SetPositionMicros`, `PlaybackRateChangeRequested` → `SetRate` (clamped), `ShuffleEnabledChangeRequested` → `SetShuffle`, and `AutoRepeatModeChangeRequested` → `SetLoopStatus` best-effort; SMTC has no volume-change-request event. `update` defaults to `SmtcMediaType::Music` for direct callers; shared `PlatformBridge::update` forwards `Video`/`Music` (`is_video_media`, Compass PR #131/#142). `update_with_media_type_and_artwork(state, media_type, artwork)` accepts an optional artwork path/URI; `smtc_logic::sanitize_artwork_url(Option<&str>)` trims, rejects empty/control chars/unsupported schemes/overlong values, normalizes Windows drive/UNC/POSIX paths to percent-encoded `file://` URIs and accepts `file://`/`http://`/`https://`, while `same_artwork` compares values in the cached update and metadata/significant change detection (`Some`/`None` or URI changes refresh metadata). `DisplayUpdater::SetThumbnail` (with `Storage_Streams` enabled by PR #131) applies artwork via `Windows::Foundation::Uri` + `RandomAccessStreamReference::CreateFromUri`, clears with `SetThumbnail(None)` when absent, and logs thumbnail failures non-fatally at debug level. Pure logic tested by `tests/windows_smtc_logic.rs`; shared `PlatformBridge::update` forwards `art_url` via `update_with_media_type_and_artwork(&SmtcState {...}, media_type, art_url)` since Compass PR #142 (merged `fb068e6`), so app-level artwork reaches `SmtcService` in code (device thumbnail behavior remains UNVERIFIED). |

## Rollout status (Phase A/B/C)

- **Phase A (post-wiring compile check):** complete. The Windows compile check compiles the
  active `windows/**` modules, Windows tests and `lumina-backend-mpv/src/renderer_windows.rs`;
  PR #63 and subsequent PR checks show `Windows compile check` passing.
- **Phase B (automated Windows test job):** complete. `windows-test` merged in PR #63 and was
  extended in PR #119/#138 to run fmt, targeted Clippy, Windows-clean `lumina-core` lib tests,
  `lumina-core` integration targets, `lumina-platform` tests and `lumina-mobile-core` tests. It
  does not run device-level UI/Explorer/installer behavior or `lumina-backend-mpv` unit tests.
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
   resource (the single custom manifest is embedded separately by
   `crates/lumina-app/lumina-player-manifest.rc`/manifest XML from PR #158), parses
   `lumina-player.wxs` as XML,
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

## Remaining work, limitations and open paths

- **UI:** reuse `lumina-ui` on GPUI's Windows backend (present). Shared UI capability gating
  (PR #132) hides/disables GPU-only features when the backend omits them; device rendering/DPI/
  theme/runtime behavior remains **UNVERIFIED**.
- **Playback:** reuse `lumina-backend-mpv`; Windows selects Rudder-owned
  `crates/lumina-backend-mpv/src/renderer_windows.rs` (WGL/OpenGL FBO + double PBO) through
  `create_renderer` (`Renderer::Windows`, `RendererKind::WglPbo`, `is_gpu() == true`; wired in
  PR #143, reported in PR #146) unless `force_software_renderer` is set or WGL/GL setup fails,
  in which case it falls back to `SwRenderer` + `hwdec=auto-safe`. WGL/GPU rendering runtime/
  device behavior remains **UNVERIFIED**. `HwDecMode::D3d11va` (`hwdec=d3d11va-copy` copy-back)
  is advertised on Windows alongside `AutoSafe`/`Off` since PR #155 (shared contract PR #140);
  all hardware-decode runtime remains **UNVERIFIED**.
- **Platform integration:** all pilot modules (named-pipe IPC, SMTC/media keys, tray,
  notifications, idle inhibit via `SetThreadExecutionState`, power actions, always-on-top and
  library watching) are merged and wired behind `PlatformBridge`/`PlatformCommand`/
  `PlatformError`. Remaining gaps are runtime/device validation, the unpackaged toast
  AUMID/COM-activator registration described above, optional SMTC device thumbnail validation,
  and optional Windows CI expansion. Shared locale/ACL/library-scan/notifier-sender/font/PCM-
  analysis/capability-honesty work has landed (PRs #129, #131, #132, #135, #137, #140).
- **App wiring:** `lumina-app` attaches SMTC to the window, embeds Windows resources and uses
  the GUI subsystem for release builds (PR #22, #60); it sets the Windows CRT numeric locale
  (PR #131). `packaging/windows/check-version-parity.sh` checks the workspace version against
  `assets/windows/lumina-player.rc` and the optional tag in the Windows release workflow; the
  value remains manual to update (currently `0.1.0`) until version bumps update it automatically.
  Extending shared `.github/scripts/check-release-versions.sh` and running packaging preflight
  on PR CI remain open shared/Beacon requests.
- **Packaging:** pilot = portable zip + per-user NSIS installer + per-user WiX MSI (unsigned
  skeleton) sharing one staged payload. `.github/workflows/release-windows.yml` builds and
  uploads unsigned workflow artifacts on `workflow_dispatch`/`v*` tags only; signing,
  GitHub Release attachment, store/winget publishing and Windows device validation remain
  separate follow-ups. The installer shortcuts do not yet register an AppUserModelID or
  `ToastActivatorCLSID` COM server for unpackaged WinRT toast identity/activation (tracked open
  item); the current code gates toast attempts off when no Start Menu shortcut confirms the
  AUMID, so unregistered/portable builds use hidden-anchor balloons directly.

## Ownership boundaries

| Owner | Windows-relevant paths |
| :--- | :--- |
| **Rudder** (Windows lead) | Modules under `crates/lumina-platform/src/windows/**`, `crates/lumina-backend-mpv/src/renderer_windows.rs` (wired in PR #143), `assets/windows/**`, `packaging/windows/**`, `docs/WINDOWS.md`, `.github/workflows/release-windows.yml` (unsigned skeleton); `crates/lumina-app/src/windows.rs` / `src/platform/windows/**` remain planned. |
| **Compass** (shared core, platform façade, app, contracts) | `crates/lumina-core/**`, shared `crates/lumina-platform/{Cargo.toml,src/lib.rs,src/dialog.rs,src/power.rs,src/ipc.rs}`, `crates/lumina-app/{build.rs,Cargo.toml,src/main.rs}`, root `Cargo.toml`/`Cargo.lock`/workspace membership/`.cargo/**`, shared interface contracts, `assets/icons/**`. Requests go via Helm -> Compass. |
| **Prism** (shared UI) | `crates/lumina-ui/**` (GPUI interface, controls, modals, i18n, theme). Requests go via Helm -> Prism. |
| **Chord** (shared playback engine) | `crates/lumina-backend-mpv/{Cargo.toml,src/lib.rs,src/frame.rs,src/engine/**,src/thumbnail.rs,src/video_probe.rs,src/renderer_sw.rs}`; Rudder owns `src/renderer_windows.rs` and Anchor owns `src/renderer_egl.rs`, `src/analysis.rs`, `tests/headless_playback.rs`. Requests go via Helm -> Chord. |
| **Beacon** (shared CI/docs) | Shared `.github/workflows/{ci,cross-platform,ohos,quality}.yml`, quality gates/configs and shared docs (including `docs/VERIFICATION.md`). Requests go via Helm -> Beacon. |
| **Anchor** | Linux modules and current Linux packaging directories `packaging/{arch,appimage,docker,scripts}/**` (planned `packaging/linux/**`), `.github/workflows/release-linux.yml`, `.github/scripts/check-release-versions.sh` (cross-platform parity additions via Helm). |
| **Tiller / Lantern** | Tiller: macOS (`crates/lumina-platform/src/macos/**`, `crates/lumina-app/src/macos.rs`, `crates/lumina-backend-mpv/src/renderer_macos.rs`, `packaging/macos/**`, `assets/macos/**`, `docs/MACOS.md`); Lantern: HarmonyOS paths (`ohos/**`, `crates/lumina-backend-ohos/**`, `crates/lumina-ohos-bridge/**`, `docs/OHOS.md`); Windows work does not touch them. |

All merged Windows PRs above respected these boundaries; `docs/WINDOWS.md` is Rudder-owned.
Shared CI/shared-doc files (including `docs/PARITY.md` and `docs/VERIFICATION.md`) are not
edited by this Windows PR.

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
  #41, #56, #131, #140); no new dependency is requested here. The existing
  `windows-sys` features cover `Win32_UI_Shell::ExtractIconW`,
  `Win32_UI_WindowsAndMessaging::{LoadIconW, DestroyIcon, RegisterWindowMessageW}` and
  `Win32_System_LibraryLoader::GetModuleFileNameW`; the existing `windows 0.61` `Media`,
  `Storage_Streams`, `UI_Notifications`, `Data_Xml_Dom`, `Win32_System_WinRT`,
  `Win32_System_Com` and `Win32_Foundation` features (Compass PR #131) cover SMTC and the WinRT
  toast path; the runtime toast gate reads Start Menu shortcut properties through raw Shell/OLE
  imports without adding a feature. WinRT toasts still need packaging shortcut AUMID
  (`System.AppUserModel.ID`) and COM activator registration for delivery/cold activation (open
  follow-up).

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

> This checklist records merged work verified on Linux/hosted runners as noted; Windows
> runner/device items remain unchecked and **UNVERIFIED** on a real Windows 10/11 device.

### Linux-verifiable and hosted CI (verified for merged work)

- [x] Pure-logic suites compile and run on Linux (and in `cargo test --workspace --locked`):
  - `crates/lumina-platform/tests/windows_named_pipe_ipc.rs` — JSON `OK`/`ERR` framing,
    launch-flag rejection message parity, `LUMINA_NO_IPC`, pipe naming/`LUMINA_PIPE` validation,
    bounded line handling and connect/probe/bind error classification.
  - `crates/lumina-platform/tests/windows_power_inhibit_logic.rs` — inhibit flags/state
    transitions, power action labels/error mapping, always-on-top style/HWND/error helpers.
  - `crates/lumina-platform/tests/windows_window_visibility_logic.rs` — hide/show/restore
    `ShowWindow` command selection, `IsIconic` restore semantics, HWND validation, `IsWindow`
    mapping and `ShowWindow` zero-return caveat.
  - `crates/lumina-platform/tests/windows_tray_notify_logic.rs` — tray menu IDs/labels/tooltip
    limits/icon state diff, notification formatting/truncation, WinRT toast XML escaping,
    artwork URI normalization, toast-vs-balloon artwork capability honesty and balloon omission.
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
- [x] Packaging/assets foundation checks (PR #16): shell syntax for `stage-windows-portable.sh`
  and `generate-icon.sh`, XML well-formedness of the WiX manifest/source, icon container/frame
  checks and synthetic-PE smoke stage test (no downloads/signing).
- [x] Unsigned packaging/release-skeleton Linux checks (PR #78): `bash -n` for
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
- [x] Repo-scope checks for PR #78: `git diff --name-only origin/main...HEAD` shows only
  `packaging/windows/**`, `assets/windows/**` (including the duplicate-manifest fix in
  `lumina-player.rc` and deletion of the draft `lumina-player.manifest`),
  `.github/workflows/release-windows.yml` and `docs/WINDOWS.md`; `git diff --check` clean;
  relative links in this file resolve; no Rust files or root manifests/lockfile changed.
- [x] Windows P1 acceptance pure-logic tests (PR #92) added to the Linux-runnable Windows test
  suites: `windows_named_pipe_ipc.rs` (forward matrix for local/Unicode/UNC/URL paths and
  enqueue/Play Now requests, launch-flag rejection parity, pipe identity override/length boundary
  and pipe-path validation), `windows_watcher_logic.rs` (per-root debounce batching across nested
  roots, rescan, structural events and separator/case-insensitive path normalization),
  `windows_tray_notify_logic.rs` (tray menu id/icon add-modify-delete lifecycle and localized
  tooltip/balloon UTF-16 handling), `windows_smtc_logic.rs` (play/pause/seek/track-switch change
  detection, all control mappings and metadata/timeline sanitization) and
  `windows_power_inhibit_logic.rs` (playback inhibit/shutdown lifecycle and fullscreen/topmost
  style-bit preservation). These run on Linux and in the hosted Windows `Windows platform tests`
  job; they do not execute Win32/GPUI UI or device runtime behavior.
- [x] W2 P1-acceptance repo-scope checks (PR #92): `git diff --name-only origin/main...HEAD`
  shows only `docs/WINDOWS.md` and `crates/lumina-platform/tests/windows_named_pipe_ipc.rs`,
  `windows_power_inhibit_logic.rs`, `windows_smtc_logic.rs`, `windows_tray_notify_logic.rs`,
  `windows_watcher_logic.rs`; no production code, shared crates, root manifests/lockfile,
  `assets/windows/**`, `packaging/windows/**` or workflow files changed; `git diff --check` clean;
  relative links in this file resolve; workflow YAML unchanged (re-parsed for validation).
- [x] Windows P2 acceptance pure-logic tests (PR #107) added to the Linux-runnable Windows test
  suites: `windows_named_pipe_ipc.rs` (playlist/subtitle/UNC/URL forwarding order, enqueue vs
  Play Now wire semantics, clean UI-shutdown rejection and malformed-request handling),
  `windows_watcher_logic.rs` (mixed nested/UNC/non-ASCII library scan batch debounce and root
  removal/rescan refresh), `windows_tray_notify_logic.rs` (localized tray labels/fallbacks,
  localized tooltip/balloon metadata, menu-only icon transitions and UTF-16 truncation without
  splitting surrogate pairs), `windows_smtc_logic.rs` (full idle/load/play/seek/pause/rate/next/
  stream/stop Now Playing session transitions, metadata/timeline/rate significance and sanitization)
  and `windows_power_inhibit_logic.rs` (Mini/fullscreen/topmost ex-style preservation and
  play/pause/resume/stop/shutdown inhibition call sequence). These run on Linux and in the hosted
  Windows `Windows platform tests` job; they do not execute Win32/GPUI/COM UI or device runtime
  behavior.
- [x] W3 P2-acceptance repo-scope checks (PR #107): `git diff --name-only origin/main...HEAD`
  shows only `docs/WINDOWS.md` and `crates/lumina-platform/tests/windows_named_pipe_ipc.rs`,
  `windows_power_inhibit_logic.rs`, `windows_smtc_logic.rs`, `windows_tray_notify_logic.rs`,
  `windows_watcher_logic.rs`; no production code, shared crates, root manifests/lockfile,
  `assets/windows/**`, `packaging/windows/**` or workflow files changed; `git diff --check` clean;
  relative links in this file resolve; workflow YAML unchanged (re-parsed for validation).
- [x] Windows P3 parity fixes (PR #123, including Tier 2 review follow-up): production changes
  are limited to `crates/lumina-platform/src/windows/**` (new `app_icon.rs`; updated
  `tray.rs`/`tray_logic.rs`, `notify.rs`/`notify_logic.rs`, `watcher.rs`/`watcher_logic.rs`,
  `smtc.rs`/`smtc_logic.rs`, plus stale module-doc cleanup in
  `always_on_top.rs`/`inhibit.rs`/`power.rs`), the Windows pure-logic test suites
  (`tests/windows_tray_notify_logic.rs`, `tests/windows_watcher_logic.rs`,
  `tests/windows_smtc_logic.rs`) and `docs/WINDOWS.md`; no shared crates, Cargo manifests/lockfile,
  `lumina-app`, assets/packaging or workflows changed. Tray/notify worker windows are hidden
  top-level windows (null parent, no `WS_VISIBLE`, never shown; not `HWND_MESSAGE`) so Explorer's
  broadcast `TaskbarCreated` reaches them; pure message-dispatch tests cover `TaskbarCreated` and
  window message classification, plus localized tooltip/balloon behavior, balloon click lparams,
  watcher `FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM` filtering with an injectable
  `WatchPathInfo` resolver, a Windows-only hidden/system ancestor + watched-root-exclusion test in
  `watcher.rs`, SMTC `SmtcMediaType`/position ticks/rate clamp/shuffle/auto-repeat command mapping
  and the video subtitle-clearing helper. Verified locally on the x64 Windows development host
  (not a clean Windows 10/11 device): `cargo test -p lumina-platform --tests --locked` (all
  platform suites pass, including the new P3 tests), `cargo check --workspace --all-targets
  --locked`, `cargo clippy -p lumina-platform --all-targets --locked` (no new warnings in changed
  files; pre-existing `lib.rs` unused-import and named-pipe warnings remain) and `cargo fmt --all
  -- --check`; hosted CI (`Format, lint and test`; `Windows compile check`; `Windows platform
  tests`) is the merge gate. Real Windows 10/11 device/Explorer/COM/libmpv runtime behavior
  (including Explorer-restart broadcast recovery) and all P3 checklist items remain
  **UNVERIFIED**.

- [x] Windows notification artwork/toast pure-logic coverage (notification-artwork PR): `tests/windows_tray_notify_logic.rs`
  covers `format_track_notification_with_fallback`, XML escaping, Windows drive/UNC/POSIX
  artwork URI normalization, HTTP(S)/`file://` acceptance, invalid/overlong rejection, toast XML
  `appLogoOverride` embedding, COM + Start-Menu AUMID registration gating
  (`should_attempt_toast`, `matches_app_user_model_id`), async-failure generation guard
  (`should_schedule_failed_fallback`, `WM_NOTIFY_FALLBACK` dispatch),
  `ARTWORK_PATH_SUPPORTED = false` (delivered default path / balloon fallback),
  `TOAST_ARTWORK_XML_SUPPORTED = true` (toast XML builder only),
  `BALLOON_ARTWORK_PATH_SUPPORTED = false` and preserved balloon truncation. The Windows-target
  compile check compiles the gated WinRT toast presenter, raw shortcut-registration probe, COM
  apartment and failure-fallback message path; actual toast/artwork/async-failure display on a
  Windows 10/11 device remains **UNVERIFIED**.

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
- [ ] Resource compilation via `build.rs`/vendored `embed-resource` (`rc.exe` or `llvm-rc`):
      embedded icon/version present and exactly one custom application manifest from
      `crates/lumina-app/lumina-player-manifest.rc`/`lumina-player.manifest.xml` (PR #158;
      `mt.exe -inputresource:lumina-player.exe;#1`, Explorer Properties/Resource Hacker).
      Verify `PerMonitorV2` (with legacy `true/pm`), `supportedOS`, `asInvoker`, `SegmentHeap`,
      Common-Controls v6, `longPathAware`, UTF-8 `activeCodePage` and root `assemblyIdentity`
      `io.github.ethanffu.LuminaPlayer` version `<workspace version>.0` in the embedded manifest;
      confirm the executable links without a duplicate `MANIFEST` resource
      (`CVT1100`/`LNK1123`), and that `assets/windows/lumina-player.rc` stays icon/`VERSIONINFO`
      only. Confirm release double-click shows no console window while debug builds keep the
      console and CLI diagnostics.
- [ ] Clean-VM portable zip smoke test (`stage-windows-portable.sh`): staged
      `Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}` and zip layout; window
      opens, local media plays through the WGL/OpenGL renderer by default (or the software
      renderer with `LUMINA_RENDERER=sw` / fallback) with `hwdec=auto-safe`, config/db actions
      work, no missing-DLL dialog; paths with spaces/non-ASCII, long paths and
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
      previous; COM/STA attach on the UI thread and clean shutdown. SMTC artwork `Storage_Streams`
      thumbnail application/clearing is implemented in Rudder `SmtcService`
      (`update_with_media_type_and_artwork`) and shared `PlatformBridge::update` forwards
      `art_url` since Compass PR #142 (merged `fb068e6`); app-level thumbnail rendering, clearing
      and stale-image behavior remain UNVERIFIED on a device.
- [ ] Tray and notifications: tray icon/menu/actions/tooltip/localized labels, Explorer restart
      re-add, `is_watcher_active`; track changes use hidden-anchor balloons by default and a
      WinRT ToastGeneric toast with cover-art artwork is attempted only when COM initialized and
      a Start Menu shortcut confirms `System.AppUserModel.ID = io.github.ethanffu.luminaplayer`.
      Synchronous toast failures and async `ToastNotification::Failed` schedule a balloon fallback
      for the same notification (expected truncation, no artwork). Verify the unregistered/
      portable build stays on balloons (current packaging does not set the shortcut AUMID/COM
      activator), and after registration verify toast/artwork/async-failure/activation behavior
      honestly.
- [ ] Idle inhibit (`SetThreadExecutionState` active/release on the same UI thread), power
      suspend/lock screen from the sleep timer (clean non-fatal errors when rejected) and
      always-on-top (`WS_EX_TOPMOST` toggle preserving other ex-style bits).
- [ ] Library watcher end-to-end on Windows: recursive watch, ~1.5 s debounce, folder change
      events reaching the UI, hidden-file filtering, UNC/verbatim paths.
- [ ] Runtime path/URI and process-tree behavior: drive-letter/UNC/verbatim CLI/IPC arguments
      and `file:///C:/...` handling; spawn-time Job Object containment plus kill-time ToolHelp
      snapshot fallback terminating ffmpeg/yt-dlp descendants on cancel/timeout (PR #159).
- [ ] Locale/font/audio-visualizer/UI extras: libmpv C numeric locale behavior (Windows CRT
      `setlocale(LC_NUMERIC, "C")` path), subtitle font selection (Windows GDI font enumeration
      and CJK/system fallback), audio visualizer (Windows named-pipe PCM analysis worker), and
      `rfd` file dialogs on Windows; all are implemented in code and remain device-UNVERIFIED.

## Windows P1 manual verification checklist

Status: **UNVERIFIED on Windows 10/11 devices.** This checklist covers the P1 user-facing flows
for the merged Windows pilot at the test commit. It extends — and does not duplicate — the
build/link/resource, named-pipe, module-wiring and packaging checklist above; use those items for
module-level diagnostics and raw artifact checks. Every device item below must stay unchecked until
a person executes it on a real Windows 10/11 x64 host/device and records the evidence.

### What CI already covers vs what needs a real Windows host/device

- **Verified in hosted CI / Linux checks (not device UI validation):** workspace format, Clippy and
  tests (`Format, lint and test`); `Windows compile check` (`cargo check --workspace --all-targets
  --locked` on `windows-latest`); `Windows platform tests` (`cargo test -p lumina-platform --tests
  --locked` on `windows-latest`, covering the Windows-only named-pipe integration suite and all
  Linux-runnable pure-logic suites, including the P1 acceptance logic tests from PR #92 for IPC
  forwarding/pipe naming, watcher debounce/path mapping, tray/notification formatting and lifecycle,
  SMTC change detection/button mapping and inhibit/topmost state); and the hosted `windows-latest`
  release-windows packaging job on PR #78 (unsigned portable zip/NSIS/MSI build, artifact
  layout/magic/`SHA256SUMS` checks and artifact upload). Linux checks do not execute Win32/GPUI
  UI code.
- **Requires a real Windows 10/11 x64 host/device (all items below UNVERIFIED):** native `rfd`
  file dialogs, GPUI windowing/fullscreen/focus/DPI and window-size persistence, libmpv playback
  through the Windows WGL/OpenGL renderer by default (or software renderer fallback) +
  `hwdec=auto-safe`, audio/subtitle track switching, the Settings
  UI and `config.toml`/SQLite persistence across process restart, playlist UI/queue restore,
  tray/menu/balloon/toast/SMTC/media keys, notification artwork/unpackaged AUMID behavior, library
  watcher notifications, and packaged portable/NSIS/MSI runtime/install behavior. Record the Windows build (`winver`/`systeminfo`), session type (local
  console or RDP), x64 host, test commit SHA, artifact SHA-256, exact steps and observed result for
  every run.

### Shared prerequisites

- A real Windows 10/11 x64 device with an interactive desktop session (not headless CI), with the
  exact Windows build recorded.
- Test media: at least one local video with audio, a local video with at least two audio tracks and
  at least two selectable subtitle tracks (or a sidecar `.srt`/`.ass` beside it), a folder with
  several media files, and a file/path with spaces or non-ASCII characters (plus a long path/UNC
  path if testing Windows path handling).
- A reachable direct URL for Open URL (for example an HTTP(S) media/HLS/RTSP test stream on a
  controlled host) and, for optional checks, `ffmpeg.exe`/`yt-dlp.exe` available on `PATH` or
  configured explicitly (see [`packaging/windows/external-tools.md`](../packaging/windows/external-tools.md)).
- An artifact or source build traceable to the recorded commit SHA, following
  [`packaging/windows/README.md`](../packaging/windows/README.md) for manual builds or the
  `lumina-player-windows-x64-unsigned` workflow artifact for packaged runs.
- Back up/clear `%APPDATA%\lumina-player\config.toml` and `library.db` (or use
  `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` overrides) before persistence tests. Confirm `%APPDATA%`
  resolution on the device and whether `LUMINA_NO_IPC`/`LUMINA_PIPE` are unset unless a specific
  diagnostic calls for them.
- Capture evidence per item: Windows build + session, commit SHA, artifact SHA-256, screenshots or
  a short screen recording, relevant `%APPDATA%\lumina-player\config.toml` contents (redact
  credentials such as API keys/proxy auth) and `RUST_LOG=info` console output for debug builds where
  available, with exact timestamps and any deviation. Pass criteria: expected result matches with no
  crash, hang, missing-DLL dialog, duplicate instance, stuck child process or unexplained
  non-fatal error.

### 1. Open local file

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** local media file(s), a folder with media, and a path containing spaces or
  non-ASCII characters; confirm `rfd` native dialogs work in the recorded session.
- **Steps:** launch `lumina-player.exe`; from the welcome shelf click `Open File`, or press
  `Ctrl+O`, or open the sidebar with `L` → Playlist tab → `Open File`; select one local file;
  repeat selecting multiple files; use `Open Folder`; drag and drop media onto the window; run
  `lumina-player.exe "C:\path\with spaces\clip.mp4"` from a terminal; launch a second instance
  with another file to exercise single-instance forwarding; also try a missing or unsupported file.
- **Expected result:** the native file dialog opens with the current-locale title and media/all-file
  filters; the chosen media starts playing and appears in the Playlist tab; a single local file
  expands to sibling media in the same folder per controller behavior, while multi-file selection,
  drag-and-drop and CLI paths expand explicit sources without unrelated siblings and deduplicate
  duplicates; paths with spaces/non-ASCII work; the second launch forwards to the primary instance
  and raises/focuses it (`--enqueue` appends rather than replaces and respects the existing
  launch-flag rejection); a missing/unsupported path shows an OSD error (`File not found`,
  `Unsupported media file`, etc.) without changing state or crashing.
- **Evidence/notes capture:** dialog and playlist screenshots, playlist row titles/count, play state
  (video frame/audio), OSD text, debug log lines and exact input paths; note any dialog focus,
  elevation or shell-extension issues under the recorded session.

### 2. Open URL

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** network access and a reachable direct stream URL (for example
  `https://.../vod.mp4`, HLS `.m3u8`, or an `rtsp://`/`rtmp://` test source); optional `yt-dlp.exe`
  for playlist resolution/quality checks; record proxy/firewall conditions.
- **Steps:** launch the app; open the URL modal with `Ctrl+U`, the sidebar Playlist → `Open URL`
  button, the welcome shelf `Open URL`, or the right-click stage context menu; inspect the modal
  (title `Open URL`, subtitle `Play a network stream or URL`, hint, stream-quality choices,
  `Cancel`/`Enqueue`/`Play Now`, and `Resolve Playlist (yt-dlp)`/`Resolve & Enqueue (yt-dlp)`);
  enter a direct URL and press Enter or click `Play Now`; repeat with `Enqueue` while something is
  playing; submit an empty and a malformed/whitespace-containing URL; with `yt-dlp.exe` present
  select a quality, confirm once and cancel once, then exercise `Resolve Playlist` on a playlist URL
  (and edit the URL/close the modal while resolving if feasible); with `yt-dlp.exe` absent confirm
  the status line and disabled/failed resolve path.
- **Expected result:** a valid direct URL closes the modal, plays immediately with `Play Now`
  (replacing the queue) or appends without interrupting current playback/start-when-idle with
  `Enqueue`; the item appears in the Playlist tab; invalid/empty URLs produce the OSD validation
  message and leave the queue unchanged; quality choice is drafted in the modal and only persisted
  to `[network] ytdl_quality` on confirm (cancel discards it); the modal shows the detected yt-dlp
  path or `yt-dlp not found`; resolve buttons are disabled without yt-dlp or an empty URL, resolved
  items load/enqueue as expected, and stale resolver results are discarded after URL edits/close.
- **Evidence/notes capture:** URL string, modal and Playlist screenshots, OSD text, `[network]`
  `config.toml` diff (`ytdl_quality`, `ytdl_enabled`, `ytdl_path`) and logs; note network/proxy/TLS
  or codec constraints separately from app defects.

### 3. Playback controls (play/pause/seek/volume)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** a local video with audio long enough for multiple seeks; playable output
  device; note the renderer/hwdec mode shown by startup logs or the `I` diagnostics overlay.
- **Steps:** open the video; press `Space` to pause and resume; with playback active press
  `Left`/`Right` (±5 s) and `Shift+Left`/`Shift+Right` (±30 s); click and drag the seek bar; press
  `Up`/`Down` and use the mouse wheel for volume (±5% per step); press `M` to mute/unmute; repeat
  near the start/end of the file to check clamping; single-click the stage to toggle playback and
  double-click the stage to toggle fullscreen without toggling playback; confirm controls auto-hide
  and reappear on mouse activity; optionally exercise `Home`? (use documented keys only) and the
  Playback/Skip menus.
- **Expected result:** `Space` toggles playing/paused (starting from idle when a queue item is
  loaded) with no audio/video freeze; relative seek moves by the documented step and shows the
  relative-seek OSD (for example `Seek +5s (0:15)` / localized equivalent), clamps at file bounds,
  and updates the seek bar/position; volume changes by 5% steps with `Volume NN%` OSD and clamps at
  the configured range, mute toggles with `Muted`/`Unmuted` OSD; mouse wheel and seek bar dragging
  behave consistently; A/V stays synchronized on the active Windows renderer (WGL/OpenGL by
  default, software fallback when forced or on WGL init failure) and no hang or leak occurs
  during rapid seeks.
- **Evidence/notes capture:** before/after position and volume values, OSD screenshots, renderer/
  `hwdec` mode, audio-device output, and any repeated-seek/memory observations; record Windows
  media/ETW or app logs for playback failures.

### 4. Audio and subtitle track selection

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** a video with at least two audio tracks and embedded subtitle tracks (plus an
  external `.srt`/`.ass` file for dialog loading); note which streams are default/auto-selected and
  test both English and non-English metadata/track names.
- **Steps:** open the media and wait for the track list to populate; press `A` repeatedly and
  observe audio changes/OSD; press `V` repeatedly for primary subtitles (Off → tracks) and
  `Shift+V` for secondary subtitles; open the subtitles/audio HUD menus (or stage right-click
  context menu) and confirm the listed track names and selection state; select a primary then a
  secondary track that was primary (and vice versa); use `U` to toggle subtitle visibility; use the
  Subtitles menu → `Load External Subtitle` to attach the sidecar file and cycle through it; try a
  subtitle file with non-UTF-8 encoding/codepage or an unsupported/missing path; if configured,
  check preferred-language selection on a media with matching language tags.
- **Expected result:** track lists populate after load and display localized track labels; `A`
  cycles `Off → each audio track → Off` and actually switches the audible stream; `V` cycles primary
  subtitles skipping the active secondary, `Shift+V` cycles secondary skipping the active primary,
  and selecting the same track for the other role clears the duplicate role rather than rendering
  it twice; explicit menu selection matches shortcut behavior; `U` hides/shows subtitles; external
  subtitle loads, appears in the track list and can be selected/cycled; invalid files or missing
  cues produce clear non-fatal OSD feedback; codepage/font rendering is observed and any
  GDI font-fallback issue is recorded.
- **Evidence/notes capture:** media stream summary (e.g. `ffprobe`/mpv track list), screenshots of
  track menus/OSD and rendered subtitles, observed audio language, external subtitle path/encoding,
  and logs around track/encoding errors.

### 5. Settings persistence across restart

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** writable `%APPDATA%\lumina-player\` (or explicit `LUMINA_CONFIG_DIR` /
  `LUMINA_DATA_DIR`), clean/backed-up `config.toml` and `library.db`; know the exact config file path
  from the app/logs before editing.
- **Steps:** launch the app and record current window size, theme/locale, volume/speed and an
  existing setting; press `Ctrl+,` to open `Settings` (title `Settings`, subtitle `Preferences are
  saved to config.toml`, tabs Playback/Video/Audio/Subtitles/Network/Appearance/Shortcuts/Stats,
  footer `Reset Defaults`/`Cancel`/`Save & Apply`); change several observable values across tabs
  (for example Playback volume/speed/repeat, Subtitles auto-load/font size/style, Appearance
  theme/language/accent, Shortcuts keybinding, Network quality), then click `Cancel` and confirm no
  change was applied/persisted; reopen, make changes including an invalid/duplicate shortcut and
  click `Save & Apply` to confirm validation blocks saving with OSD and stays on the Shortcuts tab;
  fix it and save, confirm live application (theme/locale/keymap/volume/speed/subtitles) and inspect
  `config.toml`; resize the window to a non-fullscreen size; quit with `Ctrl+Q` (or close/tray exit);
  relaunch the same artifact and verify all persisted settings and window size; (optional) test a
  malformed config file is not overwritten on load and a clean config is recreated on save.
- **Expected result:** unsaved modal drafts are not applied on Cancel; `Save & Apply` validates the
  full config first and either persists it to `%APPDATA%\lumina-player\config.toml` and applies
  live settings (including locale/theme/keymap and playback commands) or shows `Failed to save
  settings: ...` without closing; `config.toml` contains the changed fields and valid values;
  `Ctrl+Q` shuts down cleanly, saves window size when not fullscreen, persists config/queue/position,
  and exits without leftover processes; restart restores the settings and clamped window size
  (720–3840 × 440–2160) and restores the saved queue without auto-playing. Note whether a corrupt
  config loads defaults without overwriting the existing file.
- **Evidence/notes capture:** before/after `config.toml` snippets (redact secrets such as
  OpenSubtitles keys, proxy credentials and custom headers), Settings screenshots, window bounds
  before/after restart, exit/relaunch timestamps, `library.db` presence and logs for save failures.

### 6. Fullscreen

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** any local video/audio in a normal windowed size; note window bounds and
  whether menus/sidebar/modal are open; test on the recorded display/DPI configuration.
- **Steps:** open media in windowed mode; press `F`, double-click the video stage, and use the
  title-bar/context-menu fullscreen entry; while fullscreen, move the mouse and let the HUD/title
  bar auto-hide, then press `Esc`; repeat while a popup menu, sidebar, stats overlay or modal is
  open to check `Esc` precedence; exit fullscreen and verify window bounds/decorations/resize handles
  are restored; optionally toggle always-on-top (`T`) before/after fullscreen and check `Esc`/`Alt+Tab`
  behavior; test multi-monitor/DPI scaling if available.
- **Expected result:** `F` and title-bar/context-menu actions toggle fullscreen, and double-clicking
  the stage toggles fullscreen without toggling playback; the window covers the current display with
  no stale windowed resize handles; HUD/title-bar visibility/auto-hide behaves per appearance
  settings; `Esc` closes an open context/open popup menu first, otherwise exits fullscreen (and then
  remaining sidebar/modal/mini-player/stats state on subsequent presses); exiting restores the
  previous windowed bounds/decorations; window size is not overwritten while fullscreen and the last
  non-fullscreen size persists on shutdown; focus/DPI/alt-tab and media playback continue without
  crash or stuck input capture.
- **Evidence/notes capture:** window bounds before/fullscreen/after screenshots, monitor/DPI info,
  observed `Esc` sequence, always-on-top OSD (`Always on top: on/off`), and any regression in the
  existing always-on-top checklist item above.

### 7. Playlist behavior

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** a folder with at least 3–4 media files; a clean or known `library.db`; sidecar
  `.m3u` file for import/export testing; note current queue before launch.
- **Steps:** launch and open the sidebar with `L` (tabs Playlist/Library/Favorites/Saved/History/
  Transcript; default Playlist); open a folder or multiple files; click a row to play it and use
  `N`/`P` for next/previous; cycle the repeat control and observe OSD/icon; sort with `A–Z`, `Z–A`,
  `Duration`, `Reverse` and `Deduplicate`; reorder by dragging the grip handle and with the
  up/down buttons; remove a row with the close button and clear the queue with `Clear`; try the
  queue filter (and confirm reorder controls are disabled while filtered); save the queue as a
  named playlist (`Save Playlist`), load it from the `Saved` tab, add/remove a track, rename/delete
  it; import/export an `.m3u` via `Import M3U`/`Export M3U` (native dialogs); quit and relaunch
  without specifying media to verify queue restore; repeat open with `--enqueue` to verify append.
- **Expected result:** `L` toggles the sidebar and tab clicks switch content; the Playlist tab lists
  items with index/title/duration and highlights the current item; clicking/next/previous changes
  playback and highlight; repeat cycles `Off → Repeat All → Repeat One → Shuffle` with localized OSD
  and persists the default mode; sort/reverse/deduplicate/reorder/remove update order, current-item
  tracking and SQLite persistence immediately; `Clear` stops playback and resets to the empty-queue
  state with the documented hint; filter narrows rows and disables drag reordering; save/load/
  rename/delete persisted playlists and M3U import/export work with expected OSD success/failure
  feedback; relaunch restores the saved queue/cursor without auto-playing and pressing play/space
  continues from the saved cursor; `--enqueue` appends rather than replacing when a primary exists.
- **Evidence/notes capture:** playlist screenshots before/after each operation, persisted queue/
  playlist rows from `library.db` (or exported M3U contents), restart observations, OSD text and
  exact M3U paths/encodings.

### 8. Packaging smoke (portable zip, NSIS, MSI)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.** Hosted `windows-latest` build/packaging
  verification passed on PR #78, but real-device extraction/execution, installer lifecycle and
  resource/manifest rendering below remain unverified.
- **Prerequisites:** unsigned workflow artifact `lumina-player-windows-x64-unsigned` or locally
  built `dist/windows/` artifacts from [`packaging/windows/README.md`](../packaging/windows/README.md);
  clean Windows 10/11 x64 VM/user profile; PowerShell; optional Windows SDK `mt.exe` for manifest
  inspection; non-ASCII/space install path; recorded SHA-256 of all artifacts.
- **Steps:** verify artifact filenames contain `unsigned` and `SHA256SUMS` matches `Get-FileHash
  -Algorithm SHA256`; extract the portable zip to a clean folder (including a path with spaces/
  non-ASCII) and confirm layout `Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}`;
  run this section's local-file/URL/playback/settings/fullscreen/playlist flows from the portable
  folder and confirm the release build opens without a console window and loads the adjacent
  `libmpv-2.dll`; inspect executable icon/version properties and `mt.exe -inputresource:...;#1`
  for exactly one custom Lumina manifest (expected `asInvoker`/supportedOS/PerMonitorV2/
  SegmentHeap/Common-Controls v6/`longPathAware`/UTF-8 `activeCodePage`/root
  `assemblyIdentity`, no duplicate manifest) and confirm Authenticode is absent/SmartScreen warning is
  observed; install via NSIS and via the MSI on clean snapshots (per-user, no elevation), launch
  from Start Menu, check ARP metadata/icon and install path under
  `%LOCALAPPDATA%\Programs\Lumina Player`, exercise upgrade/reinstall and uninstall/repair,
  and verify files, shortcuts, HKCU/ARP keys and processes are cleaned up; verify the existing
  detailed resource/NSIS/MSI/optional-tool checklist items above with observed results.
- **Expected result:** all artifacts are non-empty, clearly labeled unsigned, hash-verified, and
  runnable from a clean machine without missing-DLL errors; portable zip layout matches exactly and
  settings/database use the expected `%APPDATA%`/override paths with no writes beside the executable
  unless documented; release exe is GUI-subsystem (no console) while debug builds keep console; one
  the custom manifest renders expected settings and icon/version metadata is visible; NSIS and MSI install
  per-user without elevation, expose Start Menu/ARP entries, support the documented upgrade/repair/
  uninstall flows and leave no leftovers or elevation prompts; unsigned expectations (SmartScreen/
  Defender reputation) are recorded without treating them as signing approval; no GitHub Release,
  store/MSIX or winget publication occurs.
- **Evidence/notes capture:** artifact names + SHA-256, `SHA256SUMS` output, zip listing, `mt.exe`
  resource dump, Explorer Properties screenshots, ARP/Start Menu screenshots, install/uninstall
  paths and leftover checks, event/log excerpts, and optional `ffmpeg.exe`/`yt-dlp.exe` detection
  results where tested.

## Windows P2 manual verification checklist

Status: **UNVERIFIED on Windows 10/11 devices.** This checklist covers the P2 core-experience
areas for the merged Windows pilot at test commit `61864be`: subtitles, media library,
history/playlists, theme/i18n, tray/Mini Player and SMTC media session. It extends — and does not
duplicate — the build/link/resource, named-pipe, module-wiring, packaging and Windows P1
checklists above. Basic track switching/playlist mechanics are already covered by P1 sections 4
and 7; the P2 sections below cross-reference those and add the P2-specific flows, styling,
persistence and platform integration. Every device item below must stay unchecked until a person
executes it on a real Windows 10/11 x64 host/device and records the evidence.

### What CI already covers vs what needs a real Windows host/device

- **Verified in hosted CI / Linux checks (not device UI validation):** workspace format, Clippy
  and tests (`Format, lint and test`); `Windows compile check` (`cargo check --workspace
  --all-targets --locked` on `windows-latest`); `Windows platform tests` (`cargo test -p
  lumina-platform --tests --locked` on `windows-latest`, covering the Windows-only named-pipe
  integration suite and all Linux-runnable pure-logic suites, including the P2 acceptance logic
  tests from PR #107 for playlist/subtitle IPC forwarding, watcher batch/root refresh,
  localized tray/tooltip/balloon state, SMTC Now Playing session transitions and
  Mini/fullscreen/topmost/inhibit transitions); and the hosted `windows-latest` release-windows
  packaging job on PR #78. Shared Linux workspace tests also cover P2 logic read-only in
  `lumina-core` (config, playlist/M3U, storage/history, smart playlists, subtitle parsing/
  search), `lumina-ui` (theme palette, typed i18n catalog, settings draft save/cancel and
  validation, close-to-tray policy, Mini Player click/fullscreen plans, open-path routing for
  subtitles/playlists, transcript cache) and `lumina-platform` (source/URI helpers, Linux
  platform tests). Linux checks do not execute Win32/GPUI UI code, libmpv rendering, WinRT/COM
  SMTC calls, Explorer shell integration or Windows native dialogs.
- **Requires a real Windows 10/11 x64 host/device (all items below UNVERIFIED):** native `rfd`
  dialogs; GPUI windowing/theme/fullscreen/DPI/window-size persistence; libmpv playback through
  the Windows WGL/OpenGL renderer by default (or software renderer fallback) +
  `hwdec=auto-safe`; subtitle discovery/rendering/fonts/codepage/dual
  subtitles/transcript extraction/online search and delay write-back; library folder picker,
  recursive scan, Grid/List rendering and live watcher refresh; SQLite history/saved/smart
  playlists, M3U import/export and queue restore via `%APPDATA%`; localized UI strings, tray
  labels/tooltips, balloon/toast notifications, artwork/AUMID behavior and native dialog labels;
  system tray icon/menu/actions, close-to-tray hide/restore and Explorer shell interactions;
  Mini Player window sizing,
  always-on-top, fullscreen restore and audio/video cards; SMTC Now Playing/lock-screen metadata,
  timeline, playback rate, hardware media keys and clean COM shutdown. Record the Windows build
  (`winver`/`systeminfo`), session type (local console or RDP), x64 host, test commit SHA,
  artifact SHA-256, exact steps and observed result for every run.
- **Known P2 limitations and deferred items (record honestly, not as regressions):**
  - **SMTC artwork forwarding landed in Compass PR #142 (merged `fb068e6`); device thumbnail
    behavior remains UNVERIFIED.** Compass PR #131 (merged `c313e85`) enabled
    `Storage_Streams`/`UI_Notifications`/`Data_Xml_Dom` and media-kind forwarding; PR #142 updates
    the shared Windows `PlatformBridge::update` arm to call
    `smtc.update_with_media_type_and_artwork(&SmtcState {...}, media_type, art_url)`, so `art_url`
    now reaches Rudder-owned `SmtcService`. The service sanitizes artwork via
    `smtc_logic::sanitize_artwork_url(Option<&str>)`, stores it in the cached update, compares it
    with `same_artwork` so artwork changes/clears trigger a metadata refresh, and calls
    `DisplayUpdater::SetThumbnail` via `Windows::Foundation::Uri` +
    `Windows::Storage::Streams::RandomAccessStreamReference::CreateFromUri` (clearing with
    `SetThumbnail(None)` when absent; thumbnail WinRT errors are non-fatal/debug-logged).
    Verify thumbnail apply/clear/no-stale-image behavior on a real device and record results;
    app-level artwork remains device-UNVERIFIED.
  - **"Follow System" language uses the Windows UI-language probe (landed in Compass PR #131).**
    `Language::resolve_locale` keeps POSIX `LC_ALL`/`LC_MESSAGES`/`LANG` as an explicit override
    when set, and otherwise probes `GetUserDefaultUILanguage` (with
    `GetUserDefaultLocaleName` fallback) mapping Chinese primary language ids to `简体中文` and
    other locales to English. Explicit `English` and `简体中文` choices work and persist; verify
    the real Windows launch behavior on the device and record it.
  - **Subtitle font detection/fallback now has a Windows GDI probe (landed in PR #129).**
    `detect_subtitle_font` enumerates installed families through `EnumFontFamiliesExW` and picks
    the configured installed family, then the first installed family from the ordered Windows
    CJK fallback list (or any Chinese-capable GDI family), then a system UI font
    (`Segoe UI`/`Arial`/first installed family), cached per preferred family. CJK/glyph fallback
    and libmpv/harfbuzz font matching must still be observed on the device and recorded.
  - **Tray/notification icons prefer the embedded Lumina icon.** `app_icon::AppIcon::load`
    tries the embedded `1 ICON` resource, then `ExtractIconW` from the current executable, then
    `IDI_APPLICATION`; confirm the notification-area icon and balloon anchor show the Lumina icon
    on a device and record the source (`app_icon.source()` debug log). Both worker windows are
    hidden top-level windows (null parent, never shown; not `HWND_MESSAGE`, because message-only
    windows do not receive broadcasts) that register `RegisterWindowMessageW("TaskbarCreated")`;
    when the broadcast arrives the tray re-adds its icon with the latest/last state and the hidden
    balloon anchor resets for the next notification (the `NIM_MODIFY` → `NIM_ADD` fallback
    remains). Explorer-restart broadcast recovery is device-UNVERIFIED; verify by restarting
    Explorer and observing logs/icon. `PlatformBridge` now calls
    `DesktopNotifier::start_with_commands(sender.clone())` (Compass PR #131), so balloon
    click-to-raise sends `PlatformCommand::Raise` in code. Track changes use hidden-anchor
    balloons by default; a WinRT ToastGeneric toast with cover-art artwork is attempted only when
    the COM apartment initialized and a Start Menu shortcut confirms `System.AppUserModel.ID =
    io.github.ethanffu.luminaplayer` (notification-artwork PR follow-up). **Open unpackaged-toast
    blocker:** packaging does not yet set that shortcut AppUserModelID (NSIS/MSI/portable
    skeleton) or register a `ToastActivatorCLSID` COM local server, so default/portable builds
    stay on balloons and never risk OS-silent toast suppression. When a registered shortcut
    allows a toast attempt, synchronous errors and async `ToastNotification::Failed` schedule a
    balloon fallback for the same notification (preserving metadata and click-to-raise); record
    whether a toast with artwork appears, whether an async failure falls back, or whether the
    unregistered build logs the balloon gate. Toast/artwork/activation behavior remains
    device-UNVERIFIED.
  - **Close-to-tray hides via the Windows helper.** Prism's shared UI parity work (PR #132)
    wires `lumina_platform::windows::window_visibility::set_window_visible` under
    `cfg(target_os = "windows")` for `SW_HIDE` (removes the taskbar/Alt-Tab entry) and
    `SW_RESTORE`/`SW_SHOW` + best-effort `SetForegroundWindow` on restore/`Raise`, and shows a
    localized error OSD if hide/restore fails; other targets keep GPUI minimize/activate and
    Linux Niri parking. Confirm restore/focus and taskbar/Alt-Tab behavior on a device; real
    Windows 10/11 runtime behavior remains UNVERIFIED.
  - **Mini Player always-on-top uses `WS_EX_TOPMOST`.** Entering Mini automatically pins when
    `mini_player_always_on_top` is true (default) and exit restores the pre-Mini pin state;
    pin toggles made while inside Mini are discarded on exit by design. Verify the OSD and
    actual z-order against another window.
  - **Single custom application manifest embedded (PR #158).**
    `longPathAware=true`, UTF-8 `activeCodePage`, root `assemblyIdentity`
    (`io.github.ethanffu.LuminaPlayer` version `<workspace version>.0`) plus `asInvoker`,
    Windows 10 `supportedOS`, PerMonitorV2/SegmentHeap/Common-Controls v6 now live in the
    Compass-owned `crates/lumina-app/lumina-player.manifest.xml` and are embedded through
    `lumina-player-manifest.rc` while the vendored `embed-resource` patch suppresses GPUI's
    bundled manifest link; `assets/windows/lumina-player.rc` must remain icon/`VERSIONINFO`-only.
    Host static guards verify the manifest content/single `RT_MANIFEST`; actual long paths
    (>260 characters), UTF-8 active-code-page behavior, DPI/assembly identity rendering and
    release linking with the custom manifest remain UNVERIFIED on Windows 10/11 devices.
    Release workflow gates, unsigned-only artifacts and signing/store/winget deferrals above
    remain unchanged.
  - **Numeric locale, audio visualizer and rfd dialogs are implemented but device-UNVERIFIED.**
    `configure_numeric_locale()` sets CRT `LC_NUMERIC=C` on Windows (PR #131); the audio
    visualizer uses the Windows named-pipe PCM analysis worker (PR #135/#137) when a GPU renderer
    is active; native `rfd` dialog behavior remains device-only.

### Shared P2 prerequisites

In addition to the shared prerequisites in the P1 checklist (recorded Windows build/session,
artifact or source build traceable to the commit SHA, backed-up `%APPDATA%\lumina-player\config.toml`
/`library.db` or `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` overrides, `RUST_LOG=info`
logs, screenshots/short recording and pass criteria), prepare:

- **Subtitle fixtures:** a local video with at least two embedded subtitle tracks (text and, if
  available, one styled ASS) plus at least two audio tracks; sidecar `.srt`, `.vtt` and `.ass`
  files beside a media file (including one with non-ASCII/CJK text); a legacy-codepage subtitle
  file (for example GB18030 or Shift-JIS) and a non-UTF-8 file to exercise encoding selection;
  optionally `ffmpeg.exe` on `PATH` or `[export] ffmpeg_path` for embedded transcript extraction
  and an OpenSubtitles API key (redact from evidence) with network access for online search. See
  [`packaging/windows/external-tools.md`](../packaging/windows/external-tools.md).
- **Library fixtures:** folders with videos and audio (mixed containers, nested subfolders,
  spaces/non-ASCII names, a hidden `.hidden`/`.git` file or folder, unsupported `.txt` files,
  audio with artist/album tags and embedded cover art); optional UNC/network folder and a
  long-path fixture; a clean or backed-up `library.db`.
- **History/playlist fixtures:** 4+ media files, at least 3 previously played items with distinct
  progress/play counts, a hand-written `.m3u`/`.m3u8` (including relative paths and a URL),
  saved queue names (including an existing name to test overwrite confirmation) and a sidecar
  copy of any expected data.
- **Theme/i18n and tray/Mini prerequisites:** English and `简体中文` available in Settings →
  Appearance; ability to switch/capture OS light/dark appearance; interactive Explorer desktop
  session with a notification area; at least one other window to check always-on-top; a local
  video (for aspect-ratio Mini size) and a local audio track (for the audio Mini card); native
  `rfd` dialogs working in the recorded session.
- **SMTC prerequisites:** Windows 10/11 interactive desktop with the system media overlay/Now
  Playing (Windows 11 Quick Settings media controls; Windows 10 volume/Now Playing and lock
  screen), hardware media keys or the on-screen media keys, and another app/window to confirm
  focus/background behavior while minimized to tray or hidden. Record the exact Windows build
  because the media overlay/lock-screen UI differs between Windows 10 and Windows 11.

### 1. Subtitles (discovery, styling, dual subtitles, transcript, encoding, delay write-back, online search)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** subtitle fixtures above; run P1 section 4 first for basic primary/secondary
  track cycling and menu semantics, then continue here. For embedded transcript extraction,
  confirm `ffmpeg.exe` availability (and test both present and absent if feasible). For online
  search, have a redacted OpenSubtitles API key and record proxy/firewall/network state.
- **Steps:**
  1. With Settings → Subtitles → `Auto-load sibling subtitles` enabled (default), open `clip.mkv`
     with a sibling `clip.srt`/`clip.zh.srt` in the same folder; open the HUD/context Subtitles
     menu and confirm the sidecar track appears in the Primary list and renders. Disable
     auto-load, Save & Apply, reopen the media and confirm the sibling is no longer auto-loaded.
  2. In Settings → Subtitles adjust and Save & Apply: subtitle font, primary/secondary font
     sizes, all codepage choices (`Auto`, `UTF-8`, `GB18030`, `Big5`, `Shift-JIS`, `EUC-KR`,
     `Windows-1252`), text color swatches, outline size, outline color, background box opacity,
     subtitle scale, vertical position, bold, `Override ASS styles`, preferred subtitle language
     list, and independent secondary subtitle color/position/scale/bold. Reopen Subtitles menu
     and verify the live values and rendered subtitles match; check
     `%APPDATA%\lumina-player\config.toml` `[subtitles]` persisted the values after restart.
  3. In the Subtitles menu verify `Hide/Show Subtitles` (`U`), `Previous Subtitle Cue`/
     `Next Subtitle Cue` (`Ctrl+Left`/`Ctrl+Right`), primary and secondary lists exclude the
     active opposite-role track, delay `−`/`+` (`Z`/`X` with the configured step), scale `−`/`+`
     (`Shift+F`/`Shift+G`, Reset), position `↑`/`↓` (Reset), and menu selection matches shortcuts.
     Select primary and secondary tracks of different languages and confirm bilingual rendering;
     selecting the same track in both roles clears the duplicate rather than rendering twice.
  4. Use `Load External Subtitle…` to attach a UTF-8 `.srt`, then repeat with `.ass`/`.vtt` and
     a legacy-codepage `.srt`; switch `Subtitle Encoding` in the menu/Settings → Subtitles and
     verify the file reloads with correct glyphs and the Transcript tab reparses. Try a missing
     or unreadable subtitle path and confirm clear non-fatal OSD feedback without stopping
     playback. Drag-and-drop media plus a sidecar subtitle together onto the window and confirm
     the subtitle attaches to the opened media; dropping a subtitle alone without media shows
     the `Open a media file before loading subtitles` OSD.
  5. With a writable external `.srt`/`.vtt`/`.ass` selected and a non-zero delay, use Subtitles
     menu → `Write Delay to Subtitle File ({delay})`; verify the file's cue timestamps shift
     atomically, the file reloads, delay resets to `0.0`, and localized OSD feedback appears.
     Confirm an embedded/extracted-cache track is refused for write-back, a zero-cue or
     read-only/unsupported file fails non-fatally, and the original file is not corrupted.
  6. Open the Transcript sidebar tab (`Subtitles` menu → `Subtitle Transcript` or `L` sidebar
     tab); with an external subtitle selected verify search, click-to-seek, per-line `Copy line`,
     `Copy all` (including a multi-line cue and an empty query), and `Alt+R` sentence repeat with
     delay applied once. Switch to a secondary-only/disabled selection and confirm the transcript
     clears. Select a local embedded text subtitle track and, with `ffmpeg` present, run
     `Extract embedded transcript`; verify loading/ready/failed/retry states, stale extraction
     discarded after switching tracks/media, and a bitmap/unsupported track shows the unsupported
     message. With `ffmpeg` absent, verify the localized missing-ffmpeg message and hint.
  7. Open Subtitles menu → `Online Subtitle Search…`: without an API key verify the localized
     no-key message; with a redacted key search by movie hash/filename, edit query/language and
     confirm stale results are discarded, download a result and verify it is saved to the video
     folder (or data `subtitles` directory) and loaded immediately; simulate a failed download/
     search and confirm non-fatal feedback. Do not include the API key in evidence.
- **Expected result:** sibling autoload follows the setting; every subtitle style option applies
  live after Save & Apply and persists in `config.toml`; primary/secondary selection, visibility,
  cue navigation, delay, scale and position update rendering with localized OSD and no duplicate
  rendering; external files load with correct glyphs under matching encoding and invalid/legacy
  paths fail cleanly; delay write-back updates only the selected writable external file with
  expected OSD and cache refusal; Transcript follows the actually selected external/embedded
  track, filters/seeks/copies/repeats correctly and handles extraction/ffmpeg states; online
  search/download validates/blocks overlapping requests and reports errors non-fatally. Record
  any CJK GDI font-fallback/tofu issue separately from app defects.
- **Evidence/notes capture:** `ffprobe`/mpv track list, subtitles/menu/Settings/Transcript
  screenshots, rendered subtitles and bilingual layout, redacted `config.toml` `[subtitles]`
  diff, subtitle file timestamp/encoding before and after write-back, OSD text, logs around
  track/encoding/font/ffmpeg/network errors and exact fixture codepages.

### 2. Media library (folders, scan, Grid/List, groups/tags, watcher refresh, persistence)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** library fixtures above; `library_auto_watch` enabled (default) in Settings →
  Playback; native `rfd` folder picker available; record whether `%APPDATA%` or
  `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` is used; `library.db` backed up.
- **Steps:**
  1. Launch with an empty/known library, press `L` and click the `Library` tab; verify the empty
     state (`No library folders`/hint). Click `Add Folder`, choose the fixture folder in the
     native dialog; verify the localized `Added folder, scanning…` OSD, `Scanning…` button label,
     folder chip with name/item count, and `Library scan finished: N items` OSD. Confirm recursive
     discovery including nested subfolders, video/audio typing, hidden files/directories and
     unsupported `.txt` files skipped, and max-depth/error behavior reported non-fatally.
  2. Exercise controls: folder chip remove (`×`) removes items/count; `Rescan` refreshes counts;
     `All`/`Video`/`Audio` kind filters; library search; `Name`/`Recent`/`Duration` sort pills
     (click active Name/Duration to toggle ascending/descending); matched-count badge; `Load
     more` when the library exceeds the page limit (optional >500-item fixture). Play/Enqueue/
     Favorite row actions work and update playback/queue/favorite state; favorite heart/tags/
     watched state render on rows with `+N` tag overflow.
  3. Switch `List`/`Grid` view; verify Grid renders 2-column virtualized cards with async disk
     cached thumbnails, progress bars, watched checkmarks and quick tag popover, and that
     scrolling/filtering drops stale thumbnails without crashes or GPU image leaks. Exercise the
     `All`/`Unwatched`/`Watched` pills and tag filter chips; switch grouping `Items`/`Artists`/
     `Albums` (Grid forces Items/List as applicable), expand groups, confirm localized `Unknown
     Artist`/`Unknown Album` buckets and group `Play All`/`Enqueue All`. Open an audio row's Edit
     Tags modal, change title/artist/album/year/track/cover art, save and confirm the row/audio
     view refreshes and persists after restart.
  4. Live watcher: with Settings → Playback → `Library auto watch` enabled and a folder watched,
     while the app is idle copy a new media file into a watched folder, create and then rename/
     remove a subfolder, and touch a hidden/non-media file. Verify after the ~1.5 s debounce the
     affected folder roots rescan automatically once (new media appears, removed/renamed items
     update, hidden/non-media changes do not trigger), and that rescan requests arriving during
     an active scan are queued and run afterwards. Then disable `Library auto watch` in Settings →
     Playback, repeat file changes and confirm no automatic rescan; re-enable it and confirm
     watcher folders are re-registered.
  5. Add a second overlapping/nested folder (and a UNC path if available); verify membership/
     counts on scan/removal and watcher rescans; remove a folder and verify its items drop without
     affecting another root. Try a non-ASCII/space folder path and note any long-path (>260
     characters) behavior separately as the custom manifest behavior above.
  6. Restart the app and confirm folders, indexed items, favorites, watched state, tags and
     edited metadata persist in `library.db`; confirm the Library tab reloads and watcher
     re-registers. Malformed/unreadable scan input should report an OSD error without corrupting
     existing rows.
- **Expected result:** Add Folder scans recursively with progress/final OSD and correct counts;
  filters/search/sort/paging return expected allowlisted results and counts; List/Grid/groups/tags
  render and update cleanly with async thumbnails and no stale result leakage; Play/Enqueue/
  Favorite/Edit Tags update UI, SQLite and restart persistence; live watcher emits debounced
  per-root rescans only for visible media/structural changes, queues scans during active scans,
  honors `library_auto_watch`, and handles nested/UNC/non-ASCII roots; removing a folder removes
  its items without disturbing other roots; errors are localized and non-fatal. Note background
  video metadata probing may depend on optional `ffmpeg.exe`/fallback libmpv probe; record skips.
- **Evidence/notes capture:** Library List/Grid/group/tag/Edit Tags screenshots, folder chips and
  counts, `library.db` inspection/queries (redact paths if needed), watcher timestamps/log lines,
  OSD text, `config.toml` `library_auto_watch`, scan durations and any skipped probes/errors.

### 3. History, saved/smart playlists, favorites, M3U and queue restore

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** history/playlist fixtures above; run P1 section 7 for basic queue/repeat/
  sort/drag behavior first; native `.m3u` import/export dialogs working; `library.db` backed up;
  note saved queue/cursor state before restart.
- **Steps:**
  1. Build history by playing several items and seek to distinct positions; open `L` → `History`;
     verify rows show title, progress bar/percent, position/duration, play count and delete button;
     filter live by title/URI (`Recent items`/filtered counts, no-match state); click a row to open/
     resume, delete one row, and use `Clear` to empty history. Verify history/resume persists across
     restart and the Welcome `Continue Watching` shelf shows resumable cards after restart. Confirm
     resume ignores the first 5 s/last 10 s per shared behavior.
  2. In `Saved`, exercise `New Playlist`, `Save Queue` (from Saved or Playlist tab), duplicate
     name handling (explicit overwrite confirmation for Save Queue; cancel leaves existing
     playlist; duplicate create reports duplicate), rename, delete, expand a playlist, add the
     current item (`+`), play a track, remove an item, and verify duplicate/empty names are
     rejected with localized feedback.
  3. Exercise `Smart Playlists`: built-ins `Recently Added`, `Most Played`, `Unwatched Videos` and
     `In Progress` expand/collapse with item counts and `Play All`/`Enqueue`; create a custom smart
     playlist (`New Smart Playlist`) using name, media kind, search, tags/all-or-any, excluded
     tags, folder scope any/all (including a deleted-folder hint), watched/resume filters, min
     play count, min/max duration validation, added-within days, sort and limit `1..=500`; preview
     matching items, save; verify duplicate-name/validation errors, edit, duplicate (unique
     localized copy name), delete, empty-rule Play All/Enqueue OSD, and persistence across restart.
  4. M3U: use playlist `Import M3U` with a relative-path `.m3u`/`.m3u8` and URL entries, and
     `Export M3U` to a native save dialog; verify localized titles/filters, `#EXTM3U`/`#EXTINF`
     output, Windows drive/UNC `file://` handling, successful import/export OSD, invalid/unreadable
     file errors, and round-trip re-import. Test drag-and-drop of a `.m3u`/`.m3u8` onto the window
     (with and without media) and confirm replace vs enqueue semantics and OSD counts.
  5. Favorites/global search: toggle favorite with `H`, title bar, audio view, audio Mini Player and
     context menu and confirm sync across views/library rows; use `Favorites` tab search, `Play
     All`, Play/Enqueue/Unfavorite and restart persistence. Open Global Search (`Ctrl+F`), verify
     merged categories (queue/library/favorites/history/saved playlists), category chips, live
     filtering and `Up`/`Down`/`Enter`/`Shift+Enter`/`Esc` navigation (Enter plays, Shift+Enter
     enqueues, Esc closes without changing playback).
  6. Single-instance/restore: with a primary instance running, launch a second invocation with a
     media path, a subtitle path, a `.m3u` playlist and `--enqueue`; verify forwarding preserves
     order, `Play Now` replaces vs `Enqueue` appends, subtitles attach appropriately, the playlist
     imports as enqueued after explicit play/enqueue rules, and a hidden primary restores/raises.
     Quit and relaunch with no media; confirm saved queue/cursor restores without auto-playing and
     `Space` continues from the saved cursor; repeat with a second `--enqueue` launch and confirm
     history/queue persistence. Confirm startup/quit leaves no stuck child processes or lock.
- **Expected result:** History accurately reflects plays/progress and search/delete/clear/restart;
  Saved/Smart playlists validate and persist names/rules/items/duplicates and empty states with
  localized OSD; M3U import/export round-trips Windows local/UNC/URL entries with error handling;
  Favorites and Global Search stay synchronized across views and keyboard navigation; named-pipe
  forwarding and CLI enqueue preserve order and playlist/subtitle routing; restart restores queue/
  cursor/history without autoplay. Layout/truncation and native dialog labels are localized.
- **Evidence/notes capture:** History/Saved/Smart/editor/Favorites/Global Search screenshots, OSD
  text, exported `.m3u` contents and imported paths/encodings, optional `library.db` query outputs
  (queue/history/playlist rows), restart timestamps and before/after queue cursor, second-instance
  command lines and forwarded order, `config.toml`/data directory paths and logs.

### 4. Theme and i18n (appearance settings, language switching, text rendering)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** clean/backed-up `config.toml`; English and `简体中文`; ability to change OS
  light/dark mode; active Explorer tray for localized tray labels/balloons; at least one CJK
  string/page for text rendering; record DPI/display scaling.
- **Steps:**
  1. Open Settings (`Ctrl+,`) → `Appearance`; inspect Language (`Follow System`/`English`/
     `简体中文`), Theme Mode (`System`/`Dark`/`Light`), six Accent swatches (`Sky`/`Violet`/
     `Emerald`/`Amber`/`Rose`/`Coral`), HUD Opacity (`60%`/`75%`/`85%`/`95%`), HUD Auto-hide
     (`1.5s`/`2.5s`/`4.0s`/`6.0s`), `Mini Player Always-on-Top`, `Close to system tray` and
     `Desktop notifications`. Note initial resolved locale/theme. With no `LC_ALL`/`LC_MESSAGES`/
     `LANG` set, confirm `Follow System` follows the Windows user UI language (Chinese UI ->
     `简体中文`, other UI languages -> English) via the merged Windows probe; then set
     `LC_ALL=zh_CN.UTF-8` (or equivalent) in the launching terminal and restart to confirm the
     POSIX-style env override still chooses `简体中文`; record actual results.
  2. Click `简体中文` and `English` chips: confirm the Settings modal and placeholders preview the
     selected language immediately; click `Cancel`/`Esc` and confirm the UI reverts to the saved
     locale and no config change is written. Set `简体中文`, choose Dark, an accent, opacity,
     auto-hide and close-to-tray/desktop-notifications toggles, click `Save & Apply`; confirm live
     application and that title bar, welcome shelf, HUD/menus, context menu, all six sidebar tabs,
     every modal, OSD, shortcut tooltips, native dialog titles/filters, tray labels/tooltip,
     balloon fallback and settings validation messages use the chosen locale. Verify `config.toml`
     `[appearance]` (`language`, `theme_mode`, `accent_color`, `hud_opacity`,
     `hud_auto_hide_secs`, `mini_player_always_on_top`, `close_to_tray`) and top-level
     `desktop_notifications` persist; restart and confirm restoration. Also test `Reset Defaults`
     then `Cancel` (draft reset only, saved config/locale unchanged).
  3. Theme modes: choose Dark then Light with each accent swatch; verify panels, sidebar, modals,
     menus, OSD, audio view and Mini Player update accent/opacity/contrast without clipped or
     unreadable text. Set System and toggle Windows light/dark appearance while the app is running;
     confirm GPUI theme sync updates, and confirm restart restores the saved mode. Verify HUD
     opacity presets visibly change HUD/menu/modal/OSD surfaces; HUD auto-hide presets change how
     long the title bar/HUD stay visible after pointer inactivity.
  4. Text rendering: in both locales render CJK, Latin, punctuation, long titles and long menu/
     settings labels; check for missing glyphs/tofu, clipping/overflow, truncated tray tooltip/
     balloon title/body (Win32 limits with valid UTF-16), and correct localized track/chapter/
     subtitle labels. Verify native Open File/Open Folder/Open URL/Load External Subtitle/Import-
     Export M3U dialogs show localized title/filter/confirm/cancel labels. Switch language and
     confirm tray menu/tooltip and a track-change toast/balloon (enable `Desktop notifications`
     and change track) use the new locale; record whether the default unregistered build uses
     balloons directly with truncation/no artwork, or (when a Start-menu shortcut confirms the
     AUMID) whether WinRT toast artwork or an async-failure balloon fallback appears.
- **Expected result:** language preview is discarded on Cancel and applied/persisted on Save &
  Apply with immediate localized UI and `config.toml` persistence; `Follow System` follows the
  Windows UI-language probe (with POSIX env override) while explicit English/`简体中文` works;
  theme System/Dark/Light, accents, opacity and auto-hide apply live and persist; CJK/Unicode
  text renders without clipping/invalid truncation; native dialogs, tray labels/tooltips and
  toast/balloon fallbacks are localized; restart restores appearance/locale, and no hardcoded
  English remains in the audited P2 flows. Record any GDI font-fallback or `Language::System`
  mismatch observed on the device rather than ignoring it.
- **Evidence/notes capture:** screenshots of both locales in Settings/title bar/HUD/sidebar/modal/
  tray/notification/dialogs, Light/Dark/System and accent comparisons, before/after redacted
  `config.toml` `[appearance]`/`desktop_notifications`, restart observations, DPI scale and logs.

### 5. Tray and Mini Player (tray actions, close-to-tray, Mini sizing/behavior, always-on-top/fullscreen)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** interactive Explorer/Notification Area; `close_to_tray` initially false and
  `mini_player_always_on_top` true (default); local video (known aspect ratio) and local audio
  track; a second top-level window to confirm always-on-top; optionally ability to restart
  `explorer.exe` to test shell recovery; P1 section 6 for base fullscreen checks.
- **Steps:**
  1. Launch the app and inspect the notification area: confirm the tray icon appears using the
     embedded Lumina icon when available (fallback `ExtractIconW`, then `IDI_APPLICATION`), hover
     tooltip shows `title\nartist · album` for a playing
     track or the localized `Lumina Player`/fallback text, and right-click menu shows localized
     dynamic `Show`/`Hide`, `Play`/`Pause`, `Next`, `Previous`, `Quit`. Click menu `Play`/`Pause`,
     `Next`, `Previous` and confirm playback/queue changes and dynamic label updates; left-click
     (`WM_LBUTTONUP`) toggles Show/Hide; `Quit` exits cleanly, removes the tray icon and leaves no
     lingering process/icon. Confirm menu-only label/visibility changes do not cause unnecessary
     shell icon churn.
  2. Enable Settings → Appearance → `Close to system tray` and Save & Apply; close the window via
     title-bar `×`/`Alt+F4` and confirm the window hides/minimizes to tray (current GPUI Windows
     preserve flag via `window.minimize_window`), playback continues, tray still responds, and
     tray `Show`/left-click restores, activates and focuses the window. Verify taskbar/Alt-Tab
     behavior and record whether a taskbar button remains. Disable close-to-tray and close again:
     app exits cleanly. With Explorer stopped/unavailable (or tray not added), confirm the app
     degrades gracefully without panic/hang and close exits (tray inactive). Restart Explorer while
     the app is running and confirm the hidden top-level tray worker window receives the
     `TaskbarCreated` broadcast and re-adds the icon (or via `NIM_ADD` on the next update if
     registration failed); record whether immediate broadcast recovery occurs and note any
     failure.
  3. Enter Mini Player from a playing video using `Ctrl+M`, title-bar button or stage context menu;
     verify localized `Mini Player` OSD, exit from fullscreen if fullscreen, sidebar/menus/modals/
     stats hidden, window resized to 420px wide with aspect-derived height clamped `180–320px`,
     and auto-topmost when `mini_player_always_on_top` is on. Confirm the auto-hiding top strip
     (drag region, pin, expand, close) and compact bottom transport/seek bar; hover to reveal,
     drag to move, pin toggles `Always on top: on/off` and actual z-order above the other window,
     `×` follows close-to-tray policy. Exit via expand, `Ctrl+M`, `Esc` (layering after fullscreen/
     modal) or double-click stage; verify `Exited Mini Player` OSD and restore of previous window
     size, sidebar visibility and pre-Mini pin state (pin changes inside Mini discarded by design).
  4. In video Mini: single-click stage toggles play/pause after the double-click delay; double-click
     exits to full player without a spurious pause; previous/play/next buttons work; click/drag the
     seek bar seeks track-relative with clamped bounds; scroll wheel behavior remains consistent
     with the main HUD if exercised; video keeps rendering without crashes.
  5. Audio/idle Mini: open a local audio track (or idle) and toggle `Ctrl+M`; verify 400×124 card
     shows artwork/disc placeholder, title/artist, favorite toggle, transport, seek bar and drag/
     pin/expand/close; single-click audio stage is ignored, double-click returns to full player;
     favorite toggle syncs back to main UI/library; close button respects close-to-tray.
  6. Window/fullscreen/topmost cross-check: normal window minimum size 320×120; restored normal
     bounds clamp to 720–3840 × 440–2160; `F`/double-click fullscreen and `Esc` precedence behave as
     P1 section 6; toggle `T`/pin before and after fullscreen and confirm `WS_EX_TOPMOST` changes
     only the topmost bit and OSD reports on/off; entering Mini from fullscreen exits fullscreen;
     exiting Mini restores non-fullscreen bounds; quit (including while in Mini) persists the last
     pre-Mini/non-fullscreen normal size, not the Mini size; restart opens at the persisted normal
     size. Confirm notification/tray tooltip behavior remains correct while in Mini.
- **Expected result:** tray icon/menu/actions/tooltip/dynamic labels and quit cleanup match state
  and locale; close-to-tray only minimizes when a tray is active and restores/focuses cleanly;
  Explorer-restart recovery works on the next update and degrades safely otherwise; Mini enters/
  exits with expected OSD, dimensions, hidden chrome, hover strip, video/audio interactions,
  always-on-top and restore semantics; fullscreen/topmost/min-size/persistence behavior matches
  P1 and Mini rules with no crash, stuck input capture, orphaned process or icon. Record tray
  icon branding/default-icon, minimize-vs-hide and shell-restart observations honestly.
- **Evidence/notes capture:** tray icon/menu/tooltip/balloon screenshots, OSD text, window bounds/
  screenshots in normal/Mini/fullscreen/always-on-top states, audio/video Mini screenshots,
  before/after `config.toml` (`close_to_tray`, `mini_player_always_on_top`, window size), Explorer
  restart notes, taskbar/Alt-Tab observations and logs.

### 6. SMTC media session (Now Playing metadata/timeline/rate, controls/media keys, lifecycle)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Prerequisites:** recorded Windows 10/11 build; local audio with title/artist/album tags and
  cover art, local video with metadata, and a metadata-less/stream fixture; Windows 11 Quick
  Settings media overlay and/or Windows 10 Now Playing/volume/lock screen available; hardware
  media keys or on-screen media keys; another media app available to compare session selection;
  debug logs available (`RUST_LOG=info` or `lumina_platform=debug`).
- **Steps:**
  1. Launch, open the tagged audio track and press Play; open the Windows media overlay/lock
     screen and locate the Lumina Player session. Confirm title/artist/album match the active
     track (sanitized non-ASCII/control characters preserved/trimmed), playback status shows
     playing/paused/stopped as appropriate, and the timeline shows start 0/current position/
     duration with seek limits matching duration. Seek in the app, pause, resume, change speed
     (`]`/`[` within `0.25–4.0x`), play the next/previous track and stop; verify the overlay
     updates each change (status, metadata, timeline/rate) without stale fields. Confirm
     sub-second progress drift does not trigger redundant updates/errors in debug logs.
  2. Test controls from the overlay and hardware media keys: Play, Pause, Play/Pause toggle,
     Stop, Next, Previous. Also exercise system seek/position change, playback rate change,
     shuffle and auto-repeat requests if the Windows 10/11 overlay exposes them (mapped to
     `SetPositionMicros`, `SetRate`, `SetShuffle`, `SetLoopStatus`; SMTC has no volume-request
     event). Confirm each maps to the app action, the overlay/tray/title bar stay in
     sync, and unsupported buttons (fast-forward/rewind/record/channel/unknown) are ignored without
     crash or stuck state. Rapidly press play/pause/next/previous and seek during rapid input;
     confirm no hang, COM error flood or missed cleanup.
  3. Metadata edge cases: switch to video with metadata and confirm overlay title/artist/album
     (media type is forwarded by the shared media-kind contract from Compass PR #131; verify
     `Video` versus `Music` behavior); test a file with missing
     title/artist/album and confirm title fallback `Lumina Player` and cleared optional fields;
     test a live/unknown-duration stream and confirm all-zero timeline/seek limits with position
     reset to zero while metadata/status still update; test a metadata-less local file and stale
     tag clearing on track switch/stop. Confirm control chars/whitespace/non-ASCII/emoji are
     sanitized as documented. Confirm cover art/thumbnail behavior honestly: Rudder
     `SmtcService::update_with_media_type_and_artwork` sanitization/change detection and
     `Storage_Streams` `SetThumbnail`/clear support have landed and shared `PlatformBridge`
     forwards `art_url` since Compass PR #142 (merged `fb068e6`); record whether artwork applies,
     clears and leaves no stale thumbnail on a device, and record any missing art as
     device-UNVERIFIED.
  4. Lifecycle/background: pause and stop notifications; close the app while playing and confirm
     the media session clears metadata/disables controls and exits without COM/STA hang or
     orphaned process; restart and confirm SMTC attaches on the first window and works again.
     Minimize/close-to-tray (P2 section 5) or fullscreen/Mini and verify media keys/overlay still
     control the session where Windows exposes it; lock the screen and verify the session/lock-
     screen controls if available. If SMTC activation fails (for example restricted Windows
     session/service context), confirm the app continues playback and logs a classified non-fatal
     `SMTC ... failed` debug message; record exact error text. Confirm theme/language changes and
     tray/balloon notifications do not break the media session.
- **Expected result:** SMTC session appears in Windows Now Playing/media overlay/lock screen and
  updates metadata, playback status, timeline and playback rate significantly on play/pause/
  seek/track/rate/stop; overlay/hardware controls map to Play/Pause/Stop/Next/Previous (plus
  best-effort position/rate/shuffle/auto-repeat requests where exposed) and unsupported buttons are
  ignored; sanitization/fallback/unknown-duration behavior is correct;
  artwork applies/clears as expected with no stale thumbnail (shared `art_url` forwarding landed
  in PR #142; device thumbnail behavior remains UNVERIFIED), shutdown clears/disables
  controls and releases COM cleanly; failures are non-fatal and classified. No crash, hang,
  stale metadata, duplicate session or orphaned process.
- **Evidence/notes capture:** Windows build/session, screenshots or short recordings of the
  media overlay/lock screen for audio/video/stream states, exact fixture metadata, key/button
  action log, observed latency/stale-field notes, debug log lines for SMTC updates/failures and
  shutdown, plus explicit note whether shared `art_url` forwarding reached `SmtcService` and
  whether thumbnail updates/stale-image clearing work on the device.

### P2 shared-layer requests resolved in merged PRs (for reference)

These earlier requests landed outside Windows-owned paths and are no longer open: Windows
UI-language probe + CRT numeric locale + owner-only config/yt-dlp DACL + tolerant library scan
hidden/system/entry errors + media-kind forwarding + notifier-sender wiring + `UI_Notifications`/
`Data_Xml_Dom`/`Storage_Streams` features (Compass PR #131); SMTC `art_url` forwarding (Compass
PR #142); Windows GDI subtitle font fallback (Chord PR #129); Windows tray true hide/restore and
`Raise` wiring + capability-gated menus/settings/shortcuts (Prism PR #132); Windows named-pipe
PCM analysis worker and availability hook (Anchor PR #135, Chord PR #137); GPU-only capability
honesty and `HwDecMode::D3d11va` contract (Compass PR #140), Windows hwdec capability arm
(Chord PR #155), and the single custom application manifest with vendored `embed-resource`
patch/static guards (Compass PR #158). They remain CI/host-verified only until validated on a
Windows 10/11 device.

- **P2 flows that remain device-only without a shared change:** libmpv subtitle rendering/font/
  codepage/embedded-transcript extraction and online search; native `rfd` dialogs and library
  scan/watcher filesystem/Grid thumbnail rendering; GPUI theme/DPI/light-dark sync and full
  localized UI rendering; Win32 Explorer tray/menu/balloon/toast/close-to-tray behavior; Mini
  Player GPUI window resize/always-on-top/fullscreen restore; SMTC COM/WinRT activation, media
  overlay/lock screen/hardware keys and clean COM shutdown; WinRT toast unpackaged AUMID/COM
  activator registration. Pure-logic tests cover only the std-only state/mapping/formatting/
  debounce layers; the notification-artwork PR does not modify shared test files outside owned tests.

## Windows P3 manual verification checklist

Status: **UNVERIFIED on Windows 10/11 devices.** This checklist covers all 11 P3 feature-parity
groups for the merged Windows pilot plus the P3 parity fixes (PR #123). It extends — and does not
duplicate — the build/link/resource, named-pipe, module-wiring, packaging, P1 and P2 checklists
above. Every device item below must stay unchecked until a person executes it on a real Windows
10/11 x64 host/device and records the evidence (Windows build + session type, commit SHA,
artifact SHA-256, exact fixtures/steps, observed result, screenshots/logs).

### Code-level status vs device validation (read before testing)

- **Verified in hosted CI / Linux checks (not device UI validation):** workspace format, Clippy
  and tests on Linux (`Format, lint and test`); `Windows compile check` (`cargo check
  --workspace --all-targets --locked` on `windows-latest`); `Windows platform tests` on
  `windows-latest` (fmt, targeted Clippy, Windows-clean `lumina-core` tests/integration targets,
  `lumina-platform` tests and `lumina-mobile-core` tests; PR #123 added the P3 pure-logic tests
  for watcher hidden/system attribute filtering (`windows_watcher_logic.rs`), SMTC media
  type/seek/rate/shuffle/auto-repeat mapping (`windows_smtc_logic.rs`), and tray
  icon/TaskbarCreated/balloon click mapping (`windows_tray_notify_logic.rs`); the
  notification-artwork PR adds toast
  XML/artwork URI coverage in `windows_tray_notify_logic.rs`); and the hosted `windows-latest`
  release-windows packaging job on PR #78. Shared Linux workspace tests also cover P3 logic
  read-only in `lumina-core` (subtitles/study tools, audio filters, video filters, analysis-free
  exports, profiles/chapters/bookmarks, state/storage), `lumina-ui` (transcript, shaders, danmaku
  overlay, export dialogs, profiles, stats) and `lumina-platform` helpers. **No CI job executes
  Win32/COM/Explorer/GPUI runtime, WinRT toast display, libmpv playback/render output,
  ffmpeg/yt-dlp subprocesses or Windows device UI.**
- **Requires a real Windows 10/11 x64 host/device (all items below UNVERIFIED):** every P3 group
  below: subtitle extraction/search/write-back and rendering; audio engine audible behavior;
  video transforms/crop/rotate/deinterlace output; HDR/SDR tone-mapping presentation; shader/
  deband/interpolation behavior; seek-thumbnail worker/cache rendering; danmaku overlay; yt-dlp
  resolution and process cleanup; ffmpeg export/contact sheets/subtitle burn-in/extraction;
  profiles/chapter-skip/bookmarks flows; sleep timer/watch stats/continue-watching UI.
- **Windows renderer status and limitations (honest current status, not regressions):**
  Windows now selects the Rust WGL/OpenGL FBO + double-PBO renderer (`renderer_windows.rs`,
  `RendererKind::WglPbo`, `is_gpu() == true`; wired in PR #143, reported in PR #146) by default
  through `create_renderer`, falling back to the `MPV_RENDER_API_TYPE_SW` software renderer when
  `force_software_renderer` (`LUMINA_RENDERER=sw`) is set or WGL/GL context setup fails.
  `EngineFeatureAvailability::for_renderer` (PR #129/#140) makes `PlaybackCapabilities` honest:
  with `RendererKind::Software` active it omits GPU-only features (`GlslShaders`, `Deband`,
  `Interpolation`, `ToneMapping`) and the visualizer; the shared UI capability gating (PR #132)
  hides/disables those controls accordingly. With `RendererKind::WglPbo` active those features
  are advertised again, and their actual WGL output remains device-**UNVERIFIED**.
  - **GLSL shaders are runtime/device UNVERIFIED on Windows.** libmpv's `glsl-shaders` pipeline
    requires a GPU VO; `renderer_windows.rs` is wired and selected by default, but actual GPU
    shader output/behavior has not been validated on a Windows 10/11 device. Under the
    `SwRenderer` fallback shaders are non-functional and the backend omits `GlslShaders`/
    `Deband`/`Interpolation`/`ToneMapping` from capabilities while PR #132 capability gating
    hides/disables the controls; on WGL the controls are available and the actual output is
    device-UNVERIFIED. Record observed behavior and do not treat it as accepted parity.
  - **Deband / motion interpolation are runtime/device UNVERIFIED on Windows.**
    `deband`/`interpolation`/`video-sync` options are passed to libmpv on the WGL/OpenGL path,
    but actual output has not been validated on a device; under the `SwRenderer` fallback they
    are non-functional (SDR 8-bit `bgra`/`bgr0` only) and are omitted from the advertised
    capabilities with controls hidden/disabled. Record observed behavior and do not treat them
    as accepted parity.
  - **HDR / tone-mapping presentation is runtime/device UNVERIFIED on Windows.**
    `tone-mapping`, `hdr-compute-peak` and color adjustments are set in mpv options; the WGL
    renderer is wired and selected by default but its actual HDR/10-bit presentation has not
    been validated on a device, while `renderer_sw.rs` outputs only 8-bit `bgra`/`bgr0` and
    omits `ToneMapping` from capabilities. `HwDecMode::D3d11va` (`hwdec=d3d11va-copy` copy-back)
    is advertised on Windows alongside `AutoSafe`/`Off` since PR #155 (shared contract PR #140);
    actual D3D11VA decode/fallback behavior on Windows hardware remains UNVERIFIED. Treat
    HDR/tone-mapping parity as UNVERIFIED until device validation.
  - **Audio visualizer uses the Windows named-pipe PCM worker (PR #135/#137).**
    `lumina-backend-mpv/src/analysis.rs` compiles a `cfg(windows)` byte-mode named-pipe worker
    with the same `AnalysisControl`/`PcmAnalysisHook` surface as the Unix FIFO, and
    `pcm_analysis_backend_available()` is true on `cfg(any(unix, windows))`. The engine
    advertises `BackendFeature::Visualizer` only when the active renderer is GPU *and* the PCM
    analysis backend is available; spectrum/waveform display/runtime on a Windows 10/11 device
    remains **UNVERIFIED**.
- **Other known P3 limitations/deferred items:**
  - SMTC artwork support (`SmtcService::update_with_media_type_and_artwork`,
    `smtc_logic::sanitize_artwork_url`/`same_artwork`, cached artwork comparison and
    `Storage_Streams` `SetThumbnail`/clear) is implemented and tested, and shared
    `PlatformBridge::update` forwards `art_url` since Compass PR #142 (merged `fb068e6`);
    device thumbnail apply/clear behavior remains UNVERIFIED. Media kind is forwarded by merged
    PR #131; SMTC has no volume-change-request event; position/rate/shuffle/auto-repeat handlers
    are best-effort and device-unverified.
  - Notifications use legacy `NIF_INFO` balloons by default; a WinRT ToastGeneric toast with
    artwork is attempted only when COM initialized and a Start Menu shortcut confirms the
    `io.github.ethanffu.luminaplayer` AppUserModelID (notification-artwork PR follow-up).
    Synchronous toast failures and async `ToastNotification::Failed` schedule balloon fallback for
    the same notification (preserving metadata/click-to-raise); shared `PlatformBridge` starts
    the notifier with `start_with_commands` (PR #131) so balloon click-to-raise sends
    `PlatformCommand::Raise`. **Unpackaged toast identity remains an open blocker:** packaging
    does not register that shortcut AppUserModelID or a `ToastActivatorCLSID` COM local server,
    so default/portable builds stay on balloons (avoiding silent toast suppression) and cold
    toast activation is unavailable; device behavior remains UNVERIFIED.
  - Watcher hidden/system filtering (PR #123) and library scan hidden/system skipping/tolerant
    child-entry errors (PR #131) are implemented; device filesystem behavior and inaccessible
    system-directory handling remain UNVERIFIED.
  - Config/yt-dlp temp-file owner-only DACL creation (PR #131 with inherited-permission fallback
    and warning on volumes without ACL support), CRT numeric locale, Windows UI-locale probe,
    GDI subtitle font fallback, named-pipe PCM analysis and the single custom application
    manifest (PR #158) are implemented; device rendering/runtime behavior remains UNVERIFIED.
- **P3 prerequisites (in addition to P1/P2 prerequisites):**
  - Subtitle fixtures: a video with styled ASS + embedded text tracks plus sidecar `.srt`/`.ass`
    (including CJK/legacy codepage) and an optional OpenSubtitles API key/network for online
    search; `ffmpeg.exe` on `PATH` or configured for embedded extraction.
  - Audio/video fixtures: multi-track video and tagged audio for EQ/crossfade/gapless/ReplayGain/
    channel mix; an HDR/10-bit clip and a 24fps/60fps clip for tone-mapping/deband/interpolation;
    at least two `.glsl`/preset shader files; a longer audio/video for sleep timer and watch
    stats.
  - Library/export/stream fixtures: a folder with dot-prefixed and Windows `FILE_ATTRIBUTE_HIDDEN`/
    `SYSTEM` entries, a sidecar/embedded `.xml`/`.json` danmaku file, a yt-dlp-resolvable URL
    (with `yt-dlp.exe` present and absent), and export/contact-sheet fixtures; `ffmpeg.exe` with
    `libx264`/`libass` where applicable.
  - Profile/chapter/bookmark fixtures: a media file with chapters, saved playback profiles, and
    bookmark export target; a clean/backed-up `library.db` and `config.toml`.

### 1. Advanced subtitle tools (dual subtitles, delay/cue seek, write-back, transcript extraction, online search)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** Shared `lumina-core` subtitles/extraction/search and `lumina-ui`
  transcript/cue logic have no Windows-specific branch beyond `cfg(unix)` temp-file/`O_NOFOLLOW`
  handling; embedded ffmpeg extraction requires `ffmpeg.exe` (`platform_capabilities.rs`).
  Windows `detect_subtitle_font` enumerates installed GDI families with preferred/CJK/system-UI
  fallback (PR #129); rendering/font matching remains device-UNVERIFIED.
- **Steps:** Run P2 sections 1 and 4 for basic discovery/styling/track selection first; then
  exercise primary/secondary dual subtitles of different languages, delay `Z`/`X` and write-back
  to a writable external `.srt`/`.vtt`/`.ass` (confirm atomic shift, reload, delay reset to 0),
  cue navigation `Ctrl+Left`/`Ctrl+Right` and menu parity, transcript tab search/click-to-seek/
  line copy/copy-all/`Alt+R` with delay applied once, embedded text track extraction with
  `ffmpeg.exe` present and absent (including bitmap track unsupported message/retry), and online
  search with/without an API key including stale-result discard and non-UTF-8/CJK/legacy-codepage
  files. Confirm a zero-cue/read-only/embedded track is refused non-fatally and the original file
  is not corrupted.
- **Expected result:** Dual subtitle rendering/color/position/scale/bold works and selecting the
  same track in both roles clears the duplicate; delay, cue seek and write-back behave as
  documented with localized OSD; transcript reflects the selected external/embedded track and
  handles extraction success/failure/retry and stale results; online search/download reports
  errors non-fatally and saves/loads results; CJK/legacy encodings render when fonts/codepages are
  available (record any observed GDI font-fallback/tofu issue in device evidence, not as parity).
- **Evidence/notes capture:** track list, subtitle/transcript screenshots, delay/write-back file
  timestamps and encoding samples, OSD/log lines, ffmpeg presence/absence and network/API-key
  redaction notes.

### 2. Audio engine (EQ, crossfade, gapless, ReplayGain, channel mix)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** EQ, crossfade, gapless, ReplayGain, audio channel mix, normalization and
  audio-delay use shared mpv options/lavfi filter builders with no Windows `cfg` divergence;
  `audio-device-list` uses mpv. The separate visualizer feed uses the Windows named-pipe PCM
  worker (PR #135/#137), advertised only on GPU renderers with the PCM backend available; device
  runtime remains UNVERIFIED.
- **Steps:** With tagged multi-channel/multi-track audio fixtures, open Settings → Audio and
  toggle/apply equalizer bands and presets, crossfade duration, gapless, ReplayGain mode,
  normalization, channel mix and audio delay, then play and compare audible/visual state; toggle
  each effect on/off live and across restart; switch output devices if multiple exist; exercise
  play/pause/resume/stop transitions with crossfade and gapless transitions; verify invalid/
  out-of-range UI values clamp and persist in `config.toml`.
- **Expected result:** Each audio feature applies audibly and persists across restart; EQ bands/
  presets, crossfade timing, gapless transitions, ReplayGain normalization, channel mix and delay
  behave without crackle/hang/crash; audio device list reflects the Windows device set; no
  regression to volume/speed/mute controls.
- **Evidence/notes capture:** audio settings diff, device names, observed audible/OSD results,
  logs for filter/device errors, and a separate note for visualizer named-pipe/PCM behavior
  (including any fallback/absence observed on the device).

### 3. Video transforms, crop, rotate and deinterlace

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** Shared `filters.rs`/`commands.rs` paths; Windows uses the active
  renderer (WGL/OpenGL by default, `SwRenderer` fallback with `hwdec=auto-safe`) and
  `SetVideoTransform` uses `video-rotate=0` plus `@lumina_rotate` lavfi and crop lavfi;
  deinterlace property is shared. No Windows-only branch beyond renderer selection; runtime
  remains device-UNVERIFIED.
- **Steps:** Open a local video; exercise rotate (`R`/menu), zoom in/out/reset, pan/drag, crop
  cycle/aspect presets and reset, deinterlace toggle on interlaced and progressive content, and
  combine rotate+crop+zoom while playing/paused/fullscreen/Mini; verify OSD/persisted values and
  reset-to-default; confirm rapid toggles during playback/seeks do not hang or corrupt frames.
- **Expected result:** Rotate/crop/zoom/pan and deinterlace update the rendered frame with correct
  orientation/cropping and localized OSD, clamp/reset properly, persist where configured, and keep
  playback/seek responsive without crash or stale frames on the active Windows renderer
  (WGL/OpenGL by default, software fallback when forced or on WGL init failure).
- **Evidence/notes capture:** before/after frame screenshots for each transform, OSD text,
  config/profile values, and logs for filter errors.

### 4. HDR, tone mapping and color

- [ ] **Status: UNVERIFIED on Windows 10/11 device.** **Renderer runtime/device limitation:
  the WGL/OpenGL renderer is wired and selected by default (PR #143) but HDR/GPU tone-mapping
  presentation is unvalidated on a device; the software fallback is 8-bit SDR only.**
- **Code-level status:** `tone-mapping`, `hdr-compute-peak` and color adjustments are shared mpv
  options (`engine/mod.rs`); Windows selects `WindowsRenderer` (WGL/OpenGL, `RendererKind::WglPbo`)
  unless forced to or falling back to `SwRenderer`, which outputs only 8-bit `bgra`/`bgr0` and
  omits `ToneMapping` from advertised capabilities. Windows `hwdec_capabilities_for_platform`
  advertises `AutoSafe`/`D3d11va` (`d3d11va-copy` copy-back)/`Off` (PR #155; shared contract PR
  #140); actual hardware-decode runtime remains device-UNVERIFIED.
- **Steps:** With an HDR10/10-bit clip and an SDR clip, open Settings → Video/Playback and cycle
  tone-mapping modes (Auto/Clip/Hable/Reinhard/BT.2390/Spline) and color adjustments; observe the
  rendered image/colors and OSD; toggle deinterlace/color reset; check the stats/info overlay and
  `hwdec` mode; confirm settings persist and clamp; record whether the active renderer (WGL by
  default, or software fallback) applies tone-mapping and whether 10-bit/HDR presentation works
  or is absent.
- **Expected result:** Commands/state/UI operate without crash or hang and settings persist; the
  WGL/OpenGL path is runtime/device UNVERIFIED for HDR/tone-mapping presentation, and the
  software fallback remains SDR 8-bit through `renderer_sw.rs` with no HDR/10-bit presentation;
  no black screen, wrong color matrix corruption beyond expected SDR conversion or filter error
  spam. Do not mark HDR parity passed until device validation.
- **Evidence/notes capture:** clip metadata (`ffprobe`), screenshots of each tone-mapping mode on
  both clips, stats/hwdec overlay, `config.toml` values and logs.

### 5. GLSL shaders and mpv-only filters (deband, interpolation)

- [ ] **Status: UNVERIFIED on Windows 10/11 device.** **Renderer runtime/device limitation:
  the WGL/OpenGL renderer is wired and selected by default (PR #143) but GLSL shader, deband
  and motion interpolation output is unvalidated on a device; under the software fallback they
  are non-functional and the backend/UI now omit and hide/disable them.**
- **Code-level status:** `apply_glsl_shaders` is wired on all targets and `deband`/`interpolation`
  options are set; Windows tries `WindowsRenderer` (`RendererKind::WglPbo`, GPU VO) first and
  falls back to `MPV_RENDER_API_TYPE_SW` (no GPU VO) when forced or on WGL init failure.
  `EngineFeatureAvailability` (PR #129/#140) omits `GlslShaders`/`Deband`/`Interpolation`/
  `ToneMapping` from `PlaybackCapabilities` when the active renderer is `Software`, and shared
  UI capability gating (PR #132) hides/disables the corresponding controls; on `WglPbo` those
  features are advertised and their actual output remains device-UNVERIFIED.
- **Steps:** Open Settings → Video shader/shader-preset UI and stage context-menu entries;
  import a `.glsl` preset, select/toggle each preset and clear it, toggle deband (`Shift+D`) and
  motion interpolation at multiple playback speeds; open the info/stats overlay and watch for
  mpv errors (`glsl-shaders`/VO failures), frame pacing changes, crash/hang or log spam; verify
  persisted shader presets and toggles across restart; confirm controls are hidden/disabled
  under `LUMINA_RENDERER=sw` and available on the default WGL/OpenGL renderer (record any
  remaining gating defect as a bug, not parity).
- **Expected result:** The UI accepts/imports/persists selections without crash; on the default
  WGL/OpenGL renderer actual shader/deband/interpolation output is device-UNVERIFIED, and under
  the software fallback no GLSL shader effect is applied and deband/interpolation provide no
  functional parity with their controls disabled/hidden. Mark the group UNVERIFIED until device
  validation.
- **Evidence/notes capture:** shader file/preset list, settings screenshot, info stats, mpv/app
  logs including any `glsl-shaders` errors, before/after frame screenshots and feature-advertising
  observation.

### 6. Seek thumbnails

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** Shared `lumina-backend-mpv/src/thumbnail.rs` worker has no Windows `cfg`
  and `local_path_mpv_url` supports `file:///C:/...`; Windows CI does not run shared backend/UI
  tests or device rendering. Cache/LRU logic is covered by Linux tests only.
- **Steps:** Open a local video (>30 s) and an audio/video playlist; hover/drag the seek bar and
  open Library Grid thumbnails (cached and uncached media); observe thumbnail generation,
  quantization, cache reuse across restart, LRU eviction under many items, missing/corrupt media
  and rapid seeks; check logs for mpv/thumbnail worker failures; confirm no UI hang or GPU image
  leak.
- **Expected result:** Thumbnails generate off the UI thread with correct timestamps/aspect,
  cache under the Windows data dir and reuse across restart, rapid seeks drop stale requests and
  LRU evicts without crash/leak; unsupported/corrupt files fail non-fatally and fall back to the
  placeholder.
- **Evidence/notes capture:** screenshots of seek preview/Grid thumbnails, cache directory/
  `library.db` evidence, timing/CPU/GPU observations and logs.

### 7. Danmaku

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** Shared `lumina-core/src/danmaku.rs` parser/layout and `lumina-ui`
  overlay; no Windows `cfg` divergence; sidecar discovery is shared.
- **Steps:** Open media with sidecar `.xml`/`.json` danmaku (and without a sidecar); toggle
  danmaku visibility, change lane/speed/font/opacity/area/blocklist settings, seek/pause/resume,
  test malformed/empty files, load a danmaku file via picker/drag-and-drop, and resize/fullscreen/
  Mini; verify OSD and persistence across restart; observe CJK rendering.
- **Expected result:** Danmaku loads, lays out, scrolls and clears without blocking playback or
  crashing; settings apply live and persist; malformed/missing files report localized non-fatal
  feedback; overlay stays aligned on resize/fullscreen/DPI.
- **Evidence/notes capture:** danmaku fixture/screenshots, settings/OSD, malformed-file errors,
  DPI/display info and logs.

### 8. yt-dlp stream resolution

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** Shared `stream.rs` binary discovery handles Windows `.exe`/PATH,
  config-file quoting and `ytdl-raw-options`; Job Object process-tree kill is wired. Compass PR
  #131 creates Windows temp yt-dlp/config files with an owner-only protected DACL (falling back
  to inherited permissions with a warning on volumes without ACL support); runtime behavior is
  device-UNVERIFIED. Windows-specific tests are Linux/CI-compiled or shell-only.
- **Steps:** With `yt-dlp.exe` on `PATH` and configured via `[network] ytdl_path`, open URL modal,
  choose stream quality, resolve a single URL and a playlist URL, enqueue/resolve with cancel/
  close/stale-response scenarios; test with `yt-dlp.exe` absent and with an invalid path; test
  proxy/custom headers/Referer/User-Agent setup (redact credentials) and cancel/kill a long
  resolution to verify no orphaned child process; inspect temp config file ACL on Windows if
  present.
- **Expected result:** Resolution, quality drafting/persistence, playlist enqueue and localized
  errors behave as documented; missing/malformed yt-dlp paths fail cleanly; cancels/timeouts
  terminate the process tree without leftover processes; temp config contains no credentials in
  argv and is removed on drop (record the observed DACL and any inherited-permission fallback
  warning if the test volume lacks ACL support).
- **Evidence/notes capture:** yt-dlp version/path, URL/modal screenshots, resolved items, redacted
  config, process list before/after cancel, logs and temp-file ACL observation.

### 9. ffmpeg export, contact sheets, subtitle burn-in and embedded transcript extraction

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** Shared export/contact-sheet/burn-in/embedded-extraction logic supports
  `ffmpeg.exe` detection and Windows filter-path escaping (`export.rs`); Job Object kills child
  trees; `contact_sheet_text.rs` uses `fontdb` system fonts (Segoe UI/Microsoft YaHei). Runtime
  requires a Windows ffmpeg build with `libx264`/`libass` as needed.
- **Steps:** With `ffmpeg.exe` present, use Export Clip to produce video/GIF/WebP, export a
  contact sheet and burn in subtitles; run embedded subtitle transcript extraction from the
  Subtitles/Transcript UI; test custom output paths/filenames with spaces/non-ASCII/special
  characters and a subtitle file path with `:`/`\`; cancel/force-fail an export and confirm child
  processes terminate and no partial file is left; repeat with `ffmpeg.exe` absent to verify
  localized missing-ffmpeg guidance; verify probe fast path/`libx264`/`libass` checks.
- **Expected result:** Exports succeed with valid media/contact sheets/burned subtitles and
  report progress/completion via localized OSD; invalid paths/codecs/cancel/timeout fail
  non-fatally with cleanup and process-tree termination; missing ffmpeg produces clear guidance;
  filenames/escaping on Windows paths work.
- **Evidence/notes capture:** ffmpeg version/encoders, input/output paths, produced file sizes/
  `ffprobe`/visual inspection, OSD/logs, process list after cancel.

### 10. Playback profiles, smart chapter skip and bookmarks

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** Shared `profiles.rs`, `chapters.rs`, `bookmark_export.rs`, controller/UI
  logic with no Windows `cfg` (only `cfg(unix)` tests); runtime unverified.
- **Steps:** Create/edit/apply/delete playback profiles with overrides (video/audio/subtitle/
  filters that exist on Windows), auto-apply rules, speed/hwdec/deband/interpolation overrides;
  open a chaptered media and exercise chapter menu/previous/next, smart chapter skip modes and
  OSD; add/remove/jump bookmarks and export them to a Windows path (including non-ASCII/space
  paths), then re-import/inspect the file; restart and verify profile/bookmark/chapter-skip
  persistence.
- **Expected result:** Profiles validate/save/apply and persist; chapter navigation and smart
  skip follow configured behavior with OSD; bookmarks seek accurately and export/import round-
  trips on Windows paths; unsupported feature overrides are clamped/handled per shared rules
  (record SW-renderer feature gaps honestly).
- **Evidence/notes capture:** profile/chapter/bookmark screenshots or dialogs, config diff,
  exported bookmark file, restart observations and logs.

### 11. Sleep timer, watch stats and continue watching

- [ ] **Status: UNVERIFIED on Windows 10/11 device.**
- **Code-level status:** Shared controller/storage/UI state (sleep timer countdown/extend,
  Pause vs Quit action, watch stats, resume/continue-watching rows) with no Windows `cfg`;
  runtime timers/UI unverified. Power actions delegate to Windows `power.rs`.
- **Steps:** Open/start a sleep timer with Pause and Quit modes, extend/cancel it, observe countdown
  OSD and expiration behavior (including while paused/stopped); play several media items to
  distinct positions to populate watch stats, History progress/play counts and Welcome
  `Continue Watching`; test resume thresholds (first 5 s/last 10 s), restart persistence and
  `Continue Watching` cards; in Quit mode confirm clean shutdown (and no unintended suspend on
  Windows unless explicitly invoked via power action).
- **Expected result:** Sleep timer counts down/extends/cancels and runs the chosen action
  without hang; Pause stops playback and Quit exits cleanly; watch stats/continue-watching/history
  persist across restart and resume obeys clamped thresholds; power actions report clean
  non-fatal errors when rejected.
- **Evidence/notes capture:** timer OSD/elapsed observations, `library.db`/`config.toml` relevant
  rows (redacted), History/Continue Watching screenshots, restart and exit timing evidence.

### P3 shared-layer requests (current status; not edited by the notification-artwork PR)

The earlier P3 requests in this document have largely landed on `main`: Compass Windows
UI-language probe, CRT numeric locale, owner-only config/yt-dlp DACL creation, library scan
hidden/system + tolerant child-entry errors, media-kind forwarding, notifier-sender wiring and
WinRT crate features (PR #131); SMTC `art_url` forwarding (PR #142); Chord/Anchor Windows GDI
font fallback, named-pipe PCM analysis and availability hook, renderer/PCM hooks, honest
SW-renderer capabilities and `HwDecMode::D3d11va` shared contract (PR #129/#135/#137/#140/#143);
Prism Windows tray true hide/restore + `Raise` and capability-honest UI gating (PR #132); Chord
Windows `AutoSafe`/`D3d11va`/`Off` hwdec capability arm (PR #155); and the single custom
application manifest with vendored `embed-resource` patch/static guards (PR #158). This branch
adds the toast-registration gate and async `Failed` balloon fallback. The items below are the
**remaining OPEN shared/owner follow-ups**.

1. **OPEN — Beacon: PR CI packaging preflight / Windows version-parity reach.**
   `.github/workflows/release-windows.yml` runs an Ubuntu `preflight` job on
   `workflow_dispatch`/`v*` only (PR #78 removed the temporary `pull_request` trigger);
   shared PR CI does not run Windows packaging preflight or validate
   `assets/windows/lumina-player.rc`/custom manifest version parity. Extend
   `.github/scripts/check-release-versions.sh` (shared release tooling) to include the Windows
   `.rc` `FILEVERSION`/`PRODUCTVERSION`/string version (matching
   `packaging/windows/check-version-parity.sh`) and/or add a lightweight Ubuntu PR-CI preflight
   step that runs shell/XML/icon checks, the `RT_MANIFEST` guard, custom-manifest/single-manifest
   guards and Windows version parity without running the full `windows-latest` packaging job.
   Keep `release-windows.yml` unsigned and `workflow_dispatch`/`v*` gated; any full packaging PR
   job requires Beacon/owner approval.

2. **OPEN — Beacon: broaden Windows CI coverage and refresh shared verification docs.**
   `cross-platform.yml` `windows-test` already runs fmt, targeted Clippy, Windows-clean
   `lumina-core` tests/integration targets, `lumina-platform` tests and `lumina-mobile-core`
   tests. Remaining: run `lumina-backend-mpv` unit tests in a hosted Windows job (needs
   libmpv import-library provisioning or a documented safe subset), consider full workspace
   Clippy once the pre-existing Windows cfg warnings in `lumina-core`/`lumina-platform` are
   fixed, and refresh Beacon-owned `docs/VERIFICATION.md` (still baselined at `47a1be2` with
   stale Windows WGL/D3D11VA/packaging notes) and `docs/PARITY.md` (the P3 note still says the
   Windows `MpvBackend` hwdec capability wiring is a follow-up and the P4 note still says no
   release workflow or CI artifact build despite `release-windows.yml` from PR #78; the
   `HwDecMode` note also still says Windows advertises only `auto-safe`/`off`) after this PR
   merges. Platform bots do not edit those Beacon-owned docs directly.

3. **OPEN — Rudder/owner: unpackaged WinRT toast identity and activation registration.**
   The notification-artwork PR gates WinRT ToastGeneric toast attempts on COM initialization plus
   a Start Menu shortcut confirming `System.AppUserModel.ID = io.github.ethanffu.luminaplayer`;
   when unregistered (current NSIS/MSI/portable packaging) it uses classic balloons directly.
   For reliable toast artwork delivery/cold activation on unpackaged Win32 Windows 10/11,
   packaging/COM registration is still required: add that `System.AppUserModel.ID` to the
   NSIS/MSI Start Menu shortcut (portable zip cannot register a shortcut automatically) and
   register/implement a `ToastActivatorCLSID` COM local server
   (`INotificationActivationCallback`) or adopt the Windows App SDK
   `DesktopNotificationManagerCompat` path for toast activation. This needs packaging/COM design,
   device validation and any signing/store consideration; after registration, async
   `Failed`→balloon fallback and toast/artwork/activation behavior remain **UNVERIFIED** on
   Windows 10/11.

## Shared-change requests (history and remaining follow-ups)

Requests 1-5 in the table below were completed by merged Compass/Rudder PRs. The current OPEN
shared/owner requests are listed in "P3 shared-layer requests (current status)" above and
summarized in "Remaining requests/follow-ups" below; they remain open until their owning modules
land changes.

| # | Request | Status |
| :--- | :--- | :--- |
| 1 | Cross-platform compile-check jobs in `.github/workflows/cross-platform.yml` | **Merged (PR #14).** `Windows compile check` and `macOS compile check` pass `cargo check --workspace --all-targets --locked`. Follow-up `windows-test` job merged in PR #63; `cargo-deny` quality gate merged in PR #37 (advisories fixed in PR #55). |
| 2 | Embed Windows resources and use the GUI subsystem (`crates/lumina-app/build.rs`, `Cargo.toml`, `main.rs`) | **Merged (PR #22); single custom manifest merged in PR #158.** `embed-resource` builds the `.rc`/icon and release builds use `windows_subsystem = "windows"`; PR #158 adds `crates/lumina-app/lumina-player-manifest.rc` + `lumina-player.manifest.xml` (root `assemblyIdentity`, `asInvoker`, Windows 10 `supportedOS`, PerMonitorV2/SegmentHeap/Common-Controls v6, `longPathAware`, UTF-8 `activeCodePage`) and a vendored `embed-resource` patch suppressing GPUI's bundled `RT_MANIFEST` link. PR #78 removed the duplicate `RT_MANIFEST` from `assets/windows/lumina-player.rc` (which stays icon/`VERSIONINFO` only); host static guards cover the single manifest. Release link/rendering/version metadata remain unverified on Windows; extending `.github/scripts/check-release-versions.sh` for the Windows `.rc`/manifest/tag version parity and running packaging preflight in PR CI remain OPEN Beacon/shared requests. |
| 3 | Fix Windows path/URI normalization (`lumina-core/src/playlist.rs`, `lumina-platform/src/lib.rs`) | **Merged (PR #22).** Drive-letter/UNC `file://` encoding/decoding, case-insensitive scheme and separator normalization, with pure tests. Runtime behavior on a device still to be validated. |
| 4 | Windows process-tree isolation/termination (`lumina-core/src/process.rs`) | **Merged (PR #22; spawn-time containment in PR #159).** PR #159 spawns isolated Windows children suspended, assigns them to a kill-on-close Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` + `TerminateJobObject`) before resuming, then applies the kill-time ToolHelp snapshot/`TerminateProcess` fallback; `windows-sys` target dependency added. Runtime cleanup on Windows still to be validated on a real device. |
| 5 | Wire W3 named-pipe IPC and Windows target dependencies/modules | **Merged (PR #25 IPC wiring/re-export, PR #41 `windows` crate for SMTC, PR #56 expanded `windows-sys` features, PR #60 `PlatformBridge`/`main.rs` wiring for watcher, power, inhibit, always-on-top, tray, notifications and SMTC attach).** Phase A/B are done; Phase C device validation is pending. |

### Remaining requests/follow-ups (not yet implemented)

- **Windows device validation (Rudder/owner):** execute the unchecked Phase C, Windows P1, P2
  and P3 manual verification checklists on real Windows 10/11 hosts and record results in
  `docs/WINDOWS.md`; include WGL/OpenGL renderer runtime/fallback validation, D3D11VA hardware
  decode capability behavior, named-pipe PCM analysis/visualizer output, toast gating/Start Menu
  AUMID detection/WinRT toast artwork/async `Failed` balloon fallback and unpackaged AUMID/COM
  activation behavior, SMTC artwork thumbnail validation, tray/taskbar/hide-restore behavior,
  ACL/DACL and locale/font behavior on real volumes/hosts, custom manifest resource/DPI/UTF-8
  active-code-page/long-path/assembly-identity rendering, and packaging validation; fix any
  defects found.
- **Open shared/owner requests (Helm -> Beacon/owner):** the current list is in the P3
  checklist's "P3 shared-layer requests" section above: Beacon PR CI packaging
  preflight/version-parity reach, optional hosted Windows `lumina-backend-mpv` test
  coverage/full Clippy follow-up, and Beacon-owned `docs/VERIFICATION.md`/`docs/PARITY.md`
  refresh after merge; Rudder/owner unpackaged WinRT toast shortcut AUMID/COM activator
  registration. Earlier P2/P3 shared requests for locale/ACL/library-scan/notifier-sender/font/
  PCM-analysis/capability-honesty/SMTC-art/tray-UI/Windows D3d11va capability arm/custom single
  manifest and spawn-time process-tree Job containment have landed
  (PRs #129/#131/#132/#135/#137/#140/#142/#143/#155/#158/#159) and only need device validation.
- **Unpackaged toast identity depth:** the current code path gates toast attempts off when no
  Start Menu shortcut confirms `TOAST_APP_ID`, so unregistered/portable builds use classic
  balloons with no artwork. Packaging must register the `System.AppUserModel.ID` shortcut
  property and COM `ToastActivatorCLSID` local server (or adopt Windows App SDK
  `DesktopNotificationManagerCompat`) for reliable WinRT toast artwork delivery/cold activation;
  after registration, async `Failed` fallback and device behavior remain UNVERIFIED.
- **Signed/published Windows release:** `.github/workflows/release-windows.yml` provides the
  unsigned `workflow_dispatch`/`v*` skeleton (pinned NSIS/WiX/libmpv provisioning, portable
  zip/NSIS/MSI builds and workflow-artifact upload only). Authenticode signing, timestamping,
  certificate/secret wiring, GitHub Release asset publication, auto-update and winget/Store
  publishing remain deferred and require separate Helm/owner approval; the hosted `windows-latest`
  workflow build/packaging job passed on PR #78 before PR #158's custom manifest, while real
  Windows 10/11 device validation and the `workflow_dispatch`/`v*` trigger paths remain to be
  recorded.
- **MSI (WiX) installer:** unsigned WiX v5 per-user MSI source and `build-msi.sh` are added as a
  skeleton sharing the staged payload. Install/repair/upgrade/uninstall and enterprise/winget
  integration remain unvalidated; NSIS + portable zip remain the primary pilot formats (rationale
  in [`packaging/windows/README.md`](../packaging/windows/README.md)).
- **SMTC artwork:** shared `PlatformBridge::update` forwards `art_url` since Compass PR #142
  (merged `fb068e6`) via `smtc.update_with_media_type_and_artwork(&SmtcState {...}, media_type,
  art_url)`; PR #131 enabled `Storage_Streams`/`UI_Notifications`/`Data_Xml_Dom` and media-kind
  forwarding. Rudder-owned `SmtcService::update_with_media_type_and_artwork`,
  `smtc_logic::sanitize_artwork_url(Option<&str>)`/`same_artwork`, cached artwork comparison and
  `Storage_Streams` `DisplayUpdater::SetThumbnail`/clear support are implemented and tested. The
  P3 PR also implements `SmtcService::update_with_media_type` and the seek/rate/shuffle/repeat
  handlers. Remaining: validate app-level thumbnail apply/clear on a real Windows 10/11 device
  (UNVERIFIED).
- **Resolved shared-layer additions for Windows (for history):** `HwDecMode::D3d11va` shared
  contract (PR #140) and Windows `AutoSafe`/`D3d11va`/`Off` hwdec capability arm (PR #155),
  Windows audio-analysis/visualizer named-pipe worker + availability (PR #135/#137), Windows CRT
  numeric locale (PR #131), Windows system-locale probe (PR #131), GDI subtitle font fallback
  (PR #129), SW-renderer capability gating + UI wiring (PR #129/#132/#140), SMTC artwork/`art_url`
  forwarding + notifier-sender wiring + WinRT crate features (PR #131/#142), Windows config/
  yt-dlp owner-only DACL creation and tolerant library scan (PR #131), WGL renderer wiring/
  reporting (PR #143/#146), the single custom application manifest with vendored
  `embed-resource` patch/static guards (PR #158), and spawn-time Windows Job Object process-tree
  containment (PR #159). All remain compile/host-test verified only until device validation.

## Proposed next Windows task

Phase A and Phase B are complete (PR #25/#56/#60 compile-check wiring and PR #63 `windows-test`
job extended by PR #119/#138; hosted checks pass). The next task is Phase C plus packaging
validation on a real Windows 10/11 device: run the Windows P1, P2 and P3 manual verification
checklists above together with the detailed module checklist (named-pipe forwarding/isolation/
stability, SMTC/media keys/artwork, tray/notifications/Start-Menu toast gating and WinRT toast
artwork/failure fallback, idle inhibit, power, always-on-top, watcher/scan, ACL/DACL,
locale/font, D3D11VA decode capability, named-pipe PCM visualizer and path/URI/process-tree
behavior), and repeat `release-windows.yml`'s steps to validate runtime DLL loading, custom
manifest/resource rendering, unsigned portable zip smoke test, NSIS and MSI
install/upgrade/uninstall behavior and optional-tool provisioning (the hosted `windows-latest`
build/packaging job already ran green on PR #78 before PR #158's custom manifest); also exercise
the `workflow_dispatch`/`v*` trigger paths (the temporary PR validation trigger has been
removed). Record OS build/session/test commit and fix any defects found. Keep the open shared
requests tracked separately: PR CI packaging preflight/Windows version parity and Beacon
`docs/VERIFICATION.md`/`docs/PARITY.md` refresh, and unpackaged toast shortcut AUMID/COM-activator
registration. After validation, request approval for Authenticode signing, GitHub Release
publication and store/winget distribution.
