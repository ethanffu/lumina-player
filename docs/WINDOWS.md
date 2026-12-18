# Windows platform

Status: **Phase 4 Windows pilot — foundation draft (2026-12-18, base main `3b7ce1d`).**
Rudder-owned paths only. Everything added in this foundation change (`packaging/windows/**`,
`assets/windows/**`, this document) is a draft: packaging, resource, icon and runtime steps are
**UNVERIFIED on Windows**, and none of it is wired into Cargo or CI yet. Nothing here downloads
binaries, signs artifacts, uses secrets, or adds a release trigger.

## Current Windows state (verified from the Linux checkout)

### Build and CI

- No Windows compile-check job is on `main` yet. Compass is adding cross-platform compile-check
  jobs on a separate branch (`ethanffu/c2-ci-matrix` has a draft
  `.github/workflows/cross-platform.yml` with `windows-latest` and `macos-15`
  `cargo check --workspace --all-targets --locked`); Rudder does not edit workflows. Until that
  lands and runs on this PR, Windows compilation is **UNVERIFIED**.
- `Cargo.lock` already contains the Windows GPUI/windowing dependencies (`gpui_platform_windows`,
  `accesskit_windows`, `windows`, `windows-sys`, ...). On non-Linux targets `lumina-app` selects
  `gpui_platform` without Wayland/X11 features.
- `lumina-backend-mpv` gates EGL/GL dependencies (`khronos-egl`, `gl`, `libloading`) and
  `renderer_egl` to `all(target_os = "linux", not(target_env = "ohos"))`; other targets use the
  cross-platform software renderer (`renderer_sw.rs`, `MPV_RENDER_API_TYPE_SW`).
- `libmpv2-sys 4.0.1` uses pregenerated bindings and emits `cargo:rustc-link-lib=mpv` with no
  pkg-config/header probe, so Windows linking needs a provisioned import library (`mpv.lib` /
  `libmpv.dll.a`) and runtime `libmpv-2.dll` (see
  [`packaging/windows/libmpv-provisioning.md`](../packaging/windows/libmpv-provisioning.md)).
- No Windows release workflow, installer wiring, resource embedding, signing or winget manifest
  exists.

### Platform and application code

- `lumina-platform` currently has **no** Windows modules. Linux desktop modules (`inhibit`,
  `mpris`, `niri`, `window`, `notify_desktop`, `tray`, `watcher`) are gated to Linux desktop; other
  targets compile fallback stubs:
  - `PlatformBridge` starts with only the command channel (no SMTC/media keys, tray,
    notifications, idle inhibitor or library watcher).
  - `set_always_on_top` returns `AlwaysOnTopOutcome::Unsupported(...)`.
  - `power::{suspend, lock_screen}` return a clean `PlatformError::Other` unsupported error.
  - `dialog.rs` uses `rfd`, which supports native Windows dialogs (still to be verified on a
    Windows device).
- `ipc.rs` keeps the shared `IpcRequest`/`IpcError` protocol on all targets, but the transport is
  `#[cfg(unix)]`. The `#[cfg(not(unix))]` stub has an `IpcServer` whose bind methods return
  `Unsupported` and `is_running() == false` / `send_request() == Err(NotRunning)`, so
  `lumina-app` starts without single-instance forwarding. Windows named-pipe transport is planned.
- `lumina-backend-mpv` audio analysis (`analysis.rs`) is Unix FIFO-only; non-Unix targets compile
  a no-op `AnalysisControl` stub, so the audio visualizer feed is inactive on Windows.
- `detect_subtitle_font` returns the preferred font name unchanged on non-Linux targets (no
  `fc-match`/`fc-list` probes); libmpv/harfbuzz font matching on Windows is unverified.
- `lumina-app/src/main.rs` has a non-Unix `configure_numeric_locale()` no-op. Locale behavior
  required by libmpv (C numeric locale) on Windows must be verified at runtime.
- `lumina-app` currently builds as a console subsystem executable on Windows (no
  `windows_subsystem` attribute) and does not embed the manifest, `.rc` resource or icon yet:
  double-click launch opens a console window, Explorer shows no app icon/version metadata, and
  DPI/manifest settings are not applied. Shared requests below cover this.
- Known shared contract gaps (documented in [`docs/OWNERSHIP.md`](OWNERSHIP.md), not fixed here):
  - `lumina-core/src/playlist.rs` `encode_file_uri` emits `file://C:%5C...` for `C:\...` instead
    of a valid `file:///C:/...`.
  - `local_file_uri_path` in `playlist.rs` and `lumina-platform/src/lib.rs` accepts only an
    optional `/`-leading local path or `localhost/...`, so drive-letter `file:///C:/...` URIs and
    UNC/verbatim paths are mishandled. `source_from_arg` shares this parser.
  - `lumina-core/src/process.rs` `isolate_process_group` is a no-op on non-Unix and
    `kill_process_tree` only kills the direct child, so cancelled ffmpeg/yt-dlp children can leak
    descendants on Windows.
- Existing Windows-aware code that is already in place: `directories::BaseDirs` config/data path
  resolution (`LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` overrides), `detect_ffmpeg_binary` and
  `detect_ytdl_binary` `.exe`/PATH handling, `lumina-core` Windows reparse-point/error handling in
  `library.rs`, and `cfg(windows)` temp-file/process branches in `export.rs`/`stream.rs`.
  `lumina-core` stays free of GPUI/libmpv/desktop dependencies.

### New in this foundation draft

- `assets/windows/lumina-player.manifest` — Windows application manifest (asInvoker, Windows
  10/11 `supportedOS`, PerMonitorV2 DPI awareness with `true/pm` fallback, `longPathAware`, UTF-8
  `activeCodePage`).
- `assets/windows/lumina-player.rc` — resource script draft (icon, manifest resource ID 1 type
  24, `VERSIONINFO` for version `0.1.0`).
- `assets/windows/lumina-player.ico` — real 7-frame 32-bit BGRA icon (16/24/32/48/64/128/256 px)
  generated from `assets/icons/lumina-player.svg` by the checked-in
  `assets/windows/generate-icon.sh` (existing `rsvg-convert` + `ffmpeg`; no new tools/downloads).
- `packaging/windows/stage-windows-portable.sh` — draft portable zip staging script (requires an
  existing Windows PE binary and `libmpv-2.dll`; validates PE `MZ` headers and refuses downloads;
  never runs signing).
- `packaging/windows/lumina-player.nsi` — draft NSIS 3 per-user installer template; chosen over
  MSI/WiX for the pilot (rationale and MSI deferral notes in
  [`packaging/windows/README.md`](../packaging/windows/README.md)).
- `packaging/windows/libmpv-provisioning.md` — manual libmpv import-library/runtime DLL
  provisioning options (shinchiro/mpv-dev prebuilt recommended for self-contained DLLs; MSYS2
  alternative with runtime closure caveats).
- `packaging/windows/external-tools.md` — manual optional ffmpeg/yt-dlp provisioning and current
  detection/config keys (`[export] ffmpeg_path`, `[network] ytdl_enabled`, `[network] ytdl_path`).

## Planned architecture (Phase 4 Windows pilot)

- **UI:** reuse `lumina-ui` on GPUI's Windows backend.
- **Playback:** reuse `lumina-backend-mpv`; baseline video presentation is the shared software
  renderer with `hwdec=auto-safe`, followed later by a Rudder-owned
  `crates/lumina-backend-mpv/src/renderer_windows.rs` (planned WGL/ANGLE FBO+PBO) wired through
  Compass-owned `lib.rs`/`engine` cfg points. Explicit `D3d11va` capability/enum work is a
  Compass-owned shared contract item per `docs/OWNERSHIP.md`.
- **Platform integration:** future `crates/lumina-platform/src/windows/**` modules behind the
  existing `PlatformBridge`/`PlatformCommand`/`PlatformError` façade: named-pipe single-instance IPC
  reusing `IpcRequest` JSON framing, SMTC + media keys, tray/notifications, idle inhibit via
  `SetThreadExecutionState`, power actions, always-on-top, and library watching. Compass wires
  `cfg` arms/module declarations and target dependencies; Rudder supplies module code and manifest
  requests.
- **App wiring:** future `crates/lumina-app/src/windows.rs` / `src/platform/windows/**` with
  Compass adding declarations/arms in `main.rs`, plus resource embedding and GUI subsystem.
- **Packaging:** pilot = portable zip + per-user NSIS installer (unsigned draft); MSI (WiX) later
  only if enterprise/winget needs it. A Windows release workflow, signing, version parity
  additions and artifact verification require separate Helm/owner approval.

## Ownership boundaries

| Owner | Windows-relevant paths |
| :--- | :--- |
| **Rudder** (Windows lead) | New modules under `crates/lumina-platform/src/windows/**`, `crates/lumina-backend-mpv/src/renderer_windows.rs`, `crates/lumina-app/src/windows.rs` / `src/platform/windows/**`; new `assets/windows/**`, `packaging/windows/**`, `docs/WINDOWS.md`, future `.github/workflows/release-windows.yml` (not added here). |
| **Compass** (shared foundation/quality) | `crates/lumina-core/**`, `crates/lumina-ui/**`, shared `crates/lumina-platform/{Cargo.toml,src/lib.rs,src/dialog.rs,src/power.rs,src/ipc.rs}`, shared `crates/lumina-backend-mpv` files, `crates/lumina-app/{Cargo.toml,src/main.rs}`, root `Cargo.toml`/`Cargo.lock`, `.github/workflows/ci.yml`, shared docs, `assets/icons/**`. Platform bots request changes via Helm; Compass writes them. |
| **Anchor** | Linux modules and `packaging/**` Linux content, `.github/workflows/release-linux.yml`, `.github/scripts/check-release-versions.sh` (cross-platform parity additions via Helm). |
| **Tiller / Lantern** | macOS (`packaging/macos`, `assets/macos`, `docs/MACOS.md`) and HarmonyOS paths; Windows work does not touch them. |

This foundation PR intentionally adds **only new files** in Rudder-owned paths. No existing
shared file, Cargo manifest, workflow, or Linux packaging file is modified.

## Build and runtime dependencies

### Build-time (Windows host)

- Rust 1.95+ (edition 2024), Windows x64 target (`x86_64-pc-windows-msvc` or `-gnu`).
- A provisioned libmpv import library and headers; link path via `RUSTFLAGS=-L
  native=<libmpv>/lib` (or equivalent). See
  [`packaging/windows/libmpv-provisioning.md`](../packaging/windows/libmpv-provisioning.md).
- Resource compiler (`rc.exe` from the Windows SDK or LLVM `llvm-rc`) once Compass wires the
  resource build step (`embed-resource` locates one).
- Optional packaging tools used only on the Windows runner: NSIS 3.x (`makensis`), `zip` + Bash
  (Git Bash) for the portable stage script. These are not installed by repository scripts.
- No new Cargo dependencies are added by this PR.

### Runtime payload

- `lumina-player.exe` plus **`libmpv-2.dll` next to it** in the staged portable folder/install dir.
- Optional external tools, not bundled by this draft:
  - `ffmpeg.exe` on `PATH` or `[export] ffmpeg_path` for exports/contact sheets/embedded
    subtitle extraction/ffmpeg probe fast path.
  - `yt-dlp.exe` on `PATH` or `[network] ytdl_enabled = true` + `[network] ytdl_path` for
    streaming-site resolution.
  See [`packaging/windows/external-tools.md`](../packaging/windows/external-tools.md).
- Config/data live under `directories::BaseDirs` (typically `%APPDATA%\lumina-player\...`; verify
  the resolved path on the device), with `LUMINA_CONFIG_DIR` / `LUMINA_DATA_DIR` overrides for
  tests and portable setups.
- Include project `LICENSE` and `NOTICE` (and upstream libmpv/codec notices when distributing the
  DLL). No code signing key or secret is referenced by any script.

## Verification checklist

### Linux-verifiable (run for this PR)

- [x] `git status --short` shows only new files under `packaging/windows/`, `assets/windows/`,
  `docs/WINDOWS.md` (no Rust/shared/CI/Linux packaging edits).
- [x] `bash -n packaging/windows/stage-windows-portable.sh assets/windows/generate-icon.sh`.
- [x] Smoke-test `stage-windows-portable.sh` into an out-of-tree temp directory using synthetic
  PE inputs (`MZ` files) and confirm the staged layout and zip entries; verify missing/non-PE
  inputs are rejected.
- [x] `xmllint --noout assets/windows/lumina-player.manifest` (well-formed XML).
- [x] Icon structure check with Python (`file`/`ffprobe` recognize 7-frame ICO; headers/entries
  point at valid DIB frames) and deterministic regeneration via `generate-icon.sh`.
- [x] `cargo fmt --all -- --check` and `git diff --check` (no Rust/file-format drift).
- [ ] Any Linux workspace check beyond fmt is unchanged by this docs/assets-only change; full
  Linux Validation remains on CI/main.

### Windows runner/device-only (NOT yet run — treat as UNVERIFIED)

- [ ] Compass's Windows compile-check job (`cargo check --workspace --all-targets --locked` on
  `windows-latest`) passes; if added to this PR, record the result. `cargo check` does not link, so
  it does not prove libmpv import-library provisioning.
- [ ] `cargo build --release --locked -p lumina-app --bin lumina-player` on Windows with libmpv
  import library; `dumpbin /dependents` / `llvm-objdump -p` shows the expected
  `libmpv-2.dll` import; DLL search path finds it next to the exe.
- [ ] Resource compilation via `rc.exe`/`embed-resource` (once wired): embedded icon/version/manifest
  present (`mt.exe -inputresource:lumina-player.exe;#1 -out:embedded.manifest`, Explorer Properties,
  Resource Hacker/sigcheck). Verify PerMonitorV2/DPI, `longPathAware`, UTF-8 `activeCodePage`,
  `supportedOS` and `asInvoker` behavior on a Windows 10 1903+/11 VM; confirm no console window on
  double-click once the GUI subsystem request lands (debug console still available).
- [ ] Clean-VM portable zip smoke test: extract, run `lumina-player.exe`, verify window opens,
  local media plays via software renderer with `hwdec=auto-safe`, config/db actions work, and no
  missing-DLL dialog appears. Test install path/username/media paths containing spaces and
  non-ASCII characters, long paths, and drive-letter/UNC/verbatim arguments.
- [ ] NSIS installer (`makensis`): per-user install without elevation; Start Menu shortcuts and
  icon; Add/Remove Programs metadata/DisplayIcon; uninstall removes files, shortcuts and HKCU
  registry keys; install/upgrade/uninstall in a non-ASCII path and with spaces; verify no
  elevation prompt and no leftover processes/files.
- [ ] Optional tools: ffmpeg clip export/GIF/WebP, contact sheet, embedded subtitle extraction,
  probe fast path, `libx264`/`libass` checks; yt-dlp detection/badge + a small site resolution or
  explicit absence behavior; `[export] ffmpeg_path` and `[network] ytdl_path` overrides.
- [ ] Windows-only follow-ups once implemented: named-pipe single-instance forwarding (including
  `--enqueue` and launch-flag rejection), `libmpv` C-locale behavior, audio-visualizer behavior
  (currently Unix FIFO-only stub), SMTC/media keys, tray, notifications, idle inhibit
  (`SetThreadExecutionState`), power suspend/lock, always-on-top, file dialogs, path/URI fixes and
  process-tree termination.

## Exact shared-change requests

Requested via Helm from Compass unless noted; no shared files are modified in this PR.

### 1. Merge the Windows compile-check job (Compass; in progress)

- **File:** `.github/workflows/cross-platform.yml` (Compass branch `ethanffu/c2-ci-matrix`, plus
  the small `ci.yml` gate if needed).
- **Why:** required validation signal for every Windows PR; run
  `cargo check --workspace --all-targets --locked` on `windows-latest` and report its result on this
  PR. No libmpv link is required for `cargo check`; a follow-up Windows build job that links libmpv
  should wait for an approved pinned provision step.

### 2. Embed Windows resources and use the GUI subsystem (Compass; Helm approves new build-dependency)

- **Files:** `crates/lumina-app/build.rs` (new), `crates/lumina-app/Cargo.toml`,
  `crates/lumina-app/src/main.rs`.
- **Why:** without these, the `.rc`, manifest and `.ico` are dead assets, Explorer shows no
  icon/version metadata, DPI/UTF-8 manifest settings are not applied, and release double-click
  launches a console window.
- **`crates/lumina-app/src/main.rs` (top of file):**
  ```rust
  // Hide the console window for double-clicked release builds on Windows.
  // Debug builds keep the console for logs and CLI diagnostics.
  #![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
  ```
  Verify release CLI use (`--version`, error messages) on Windows; if visible CLI output is
  required in release, add an attach-console path instead.
- **`crates/lumina-app/Cargo.toml`:**
  ```toml
  [target.'cfg(windows)'.build-dependencies]
  embed-resource = "3"
  ```
  (Helm approval needed for the new build-only dependency + `Cargo.lock` update; if dependency
  addition is rejected, a custom `build.rs` can invoke `rc.exe`/`llvm-rc` directly and emit the
  generated `.res`/`.o` via `cargo:rustc-link-arg`, at the cost of more toolchain-path handling.)
- **`crates/lumina-app/build.rs` (new, draft; verify `embed-resource` API/working directory on
  Windows):**
  ```rust
  fn main() {
      #[cfg(target_os = "windows")]
      {
          println!("cargo:rerun-if-changed=../../assets/windows/lumina-player.rc");
          println!("cargo:rerun-if-changed=../../assets/windows/lumina-player.manifest");
          println!("cargo:rerun-if-changed=../../assets/windows/lumina-player.ico");
          embed_resource::compile(
              "../../assets/windows/lumina-player.rc",
              embed_resource::NONE,
          )
          .manifest_required()
          .expect("failed to embed Windows resources");
      }
  }
  ```
  The `.rc` resource paths (`../../assets/windows/...`) assume the Cargo build-script working
  directory is `crates/lumina-app`; if `rc.exe` resolves them differently, pass the
  `assets/windows` include directory or adjust the paths in `lumina-player.rc`.
- **Version parity follow-up (Anchor-owned script via Helm):** when the workspace version changes,
  update `FILEVERSION`/`PRODUCTVERSION`/strings in `assets/windows/lumina-player.rc` and
  `assemblyIdentity version` in `assets/windows/lumina-player.manifest`; ideally extend
  `.github/scripts/check-release-versions.sh` to assert both match `Cargo.toml` (plus
  `0.1.0` → `0.1.0.0` mapping) to prevent drift.

### 3. Fix Windows path/URI normalization (Compass)

- **Files:** `crates/lumina-core/src/playlist.rs` (`encode_file_uri`, `local_file_uri_path`,
  `source_from_arg`/callers); `crates/lumina-platform/src/lib.rs` (`local_file_uri_path`,
  `source_from_arg`). Rudder will add Windows-focused tests under its owned
  `crates/lumina-platform/tests/windows_*.rs` in a follow-up task.
- **Why:** current `encode_file_uri` produces `file://C:%5C...` and the parser only accepts
  `/`-leading local paths or `localhost/...`, so Windows drive-letter `file:///C:/...` URIs (from
  MPRIS-like consumers, file managers, IPC, queue formats) are rejected or mangled, and relative
  path resolution/opening that packaging relies on is brittle.
- **Expected contract (concrete cases):**
  - `encode_file_uri(Path::new(r"C:\Users\me\clip 1.mp4"))` →
    `file:///C:/Users/me/clip%201.mp4` (drive colon preserved, `/` separators, percent-encode
    non-ASCII/space bytes as UTF-8).
  - `source_from_arg("file:///C:/Users/me/My%20Movie.mp4")` on Windows → `MediaSource::LocalPath`
    `C:\Users\me\My Movie.mp4`; `file://localhost/C:/...` likewise.
  - `source_from_arg(r"C:\Users\me\clip.mp4")` and `source_from_arg("C:/Users/me/clip.mp4")`
    remain `LocalPath` without scheme parsing; `\\server\share\clip.mp4` stays a local/UNC path
    (agreed canonical UNC URI form should be documented with tests).
- **Sketch (both `local_file_uri_path` copies, `cfg(windows)`/platform-neutral helper):**
  ```rust
  // Accept file:///C:/... (rest = "/C:/...") and file://localhost/C:/...
  // by stripping a leading '/' before a drive-letter prefix on Windows.
  // Prefer a single shared helper in lumina-core re-exported/used by
  // lumina-platform to avoid the current duplicated parsers drifting.
  ```
  Keep existing Unix behavior and existing tests passing; add `#[cfg(windows)]` (or pure
  drive-letter helper) regression tests in Compass-owned files.

### 4. Windows process-tree isolation/termination (Compass; design after W4)

- **File:** `crates/lumina-core/src/process.rs`.
- **Why:** `isolate_process_group` currently no-ops and `kill_process_tree` only calls
  `child.kill()` on Windows, so cancelled/timed-out ffmpeg exports, subtitle extraction and
  yt-dlp probes can leave child processes running. Ownership doc already records Windows process
  spawning as target-gated minimal Win32 FFI or an approved target dependency handled by Compass
  after Rudder's W4 design.
- **Request:** approve/implement a Windows path using a Job Object
  (`CreateJobObjectW` + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`/`TerminateJobObject`, or an approved
  `windows-sys` dependency) with the same `isolate_process_group`/`kill_process_tree` contract;
  alternatives like `taskkill /T /F` should only be a documented fallback. Rudder will supply
  Windows tests in owned test files. Not blocking packaging; blocking reliable export cleanup on
  Windows devices.

### 5. Named-pipe IPC and platform bridge wiring for the next Windows task (Compass; Helm approves target deps)

- **Files (future, not this PR):** `crates/lumina-platform/src/ipc.rs`,
  `crates/lumina-platform/src/lib.rs`, `crates/lumina-platform/Cargo.toml`,
  `crates/lumina-app/src/main.rs`.
- **Why:** `main.rs` imports `lumina_platform::ipc::{self, IpcRequest, IpcServer}` unconditionally;
  the non-Unix stub currently compiles but gives no single-instance forwarding. To let Rudder
  implement Windows named-pipe IPC under `crates/lumina-platform/src/windows/**`, Compass needs to
  declare the module and have the non-Unix stub delegate to it while preserving `IpcRequest` JSON
  framing, `IpcError` variants, launch-flag rejection and `LUMINA_NO_IPC` behavior.
- **Sketch:**
  ```rust
  // crates/lumina-platform/src/lib.rs (Compass)
  #[cfg(target_os = "windows")]
  pub mod windows;

  // crates/lumina-platform/src/ipc.rs (Compass; replace/redirect non-unix stub)
  #[cfg(target_os = "windows")]
  pub use crate::windows::ipc::{IpcServer, is_running, send_request};
  ```
  with target dependencies in `crates/lumina-platform/Cargo.toml` (proposed: `windows-sys` with
  `Win32_Foundation`, `Win32_Storage_FileSystem`, `Win32_Security`, `Win32_System_Pipes`,
  `Win32_System_IO`, `Win32_System_Threading` features; Helm approval + lockfile update). SMTC,
  tray, notifications, idle-inhibit and power modules can use the same `#[cfg(target_os =
  "windows")] pub mod windows;` declaration later; Rudder provides pure-logic helpers and
  module code/tests in owned paths.

## Proposed next Windows task

After Compass's Windows compile-check job and resource/subsystem request land, the natural next
slice is **W3: Windows single-instance named-pipe transport + pure-logic tests** in
`crates/lumina-platform/src/windows/**` (and `crates/lumina-platform/tests/windows_*.rs`) against
the shared `IpcRequest` protocol, with the Compass wiring request above, followed by a Windows
runner job that builds with a pinned libmpv provision and runs the portable zip/NSIS smoke
checklist.
