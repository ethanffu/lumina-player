# Windows platform

Status: **Phase 4 Windows pilot — W3 named-pipe IPC merged, device validation pending (2026-12-18,
branch `ethanffu/win-device-checklist`, base main `be31bc6`).** The foundation work and W3
transport are merged on `main`: PR #14 added the cross-platform compile checks, PR #16 added the
packaging/assets foundation (`docs/WINDOWS.md`, `assets/windows/**`, `packaging/windows/**`),
PR #22 added the shared Windows fixes, and PR #24 merged the W3 transport under
`crates/lumina-platform/src/windows/**` and
`crates/lumina-platform/tests/windows_named_pipe_ipc.rs`.
The wiring PR below (Compass Item 52 part-d, branch `ethanffu/item52-win-ipc-wiring`, PR #25) is
not merged yet, so the existing `Windows compile check` still passes without compiling W3. Rollout
is staged: **Phase A** (post-wiring Windows compile check) happens when that wiring PR merges;
**Phase B** (automated `windows-test` job in `.github/workflows/cross-platform.yml` running
`cargo test -p lumina-platform --tests --locked` plus
`crates/lumina-platform/tests/windows_named_pipe_ipc_win.rs`) is **approved** and will be added by
Compass once PR #25 and the test file are merged; **Phase C** (manual Windows 10/11 device checklist
below) remains **UNVERIFIED** until a human runs it. This PR changes only `docs/WINDOWS.md`. Nothing
here downloads binaries, signs artifacts, uses secrets, or adds a release trigger. Windows
compilation and runtime of W3 remain **UNVERIFIED on a Windows runner/device**.

## Current Windows state (verified from the Linux checkout)

### Build and CI

- Cross-platform compile checks are on `main` (`.github/workflows/cross-platform.yml`, merged
  in PR #14): the `Windows compile check` job runs
  `cargo check --workspace --all-targets --locked` on `windows-latest` with read-only permissions
  and a 30-minute timeout, alongside a `macOS compile check` on `macos-15`. It is a compile-only
  gate (no libmpv link, no Windows runtime tests); Rudder does not edit workflows.
- The packaging/resource/icon foundation from PR #16 is merged on `main` (`868bbf0`):
  `assets/windows/**` and `packaging/windows/**` are present. Packaging and resource steps remain
  **UNVERIFIED on Windows** until run on a Windows runner/device.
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

### W3 Windows named-pipe IPC (merged in PR #24)

- **Module layout (Rudder-owned):**
  - `crates/lumina-platform/src/windows/mod.rs` — declares `pub mod ipc;` and
    `pub mod ipc_logic;` (Compass adds `#[cfg(target_os = "windows")] pub mod windows;` to
    `lib.rs`).
  - `crates/lumina-platform/src/windows/ipc.rs` — `windows-sys` transport behind the shared
    protocol: `IpcServer::{bind, bind_with_handler, bind_at, requests, pipe_name, shutdown}`,
    `is_running`, `is_running_at`, `send_request`, `send_request_to`, `pipe_name`, and
    `RequestHandler`.
  - `crates/lumina-platform/src/windows/ipc_logic.rs` — pure, std/serde-only helpers for pipe
    naming/validation, `LUMINA_NO_IPC` / `LUMINA_PIPE` parsing, JSON `OK`/`ERR` wire framing,
    launch-flag rejection text, bounded line classification, reply parsing, and Win32
    connect/probe/bind error classification.
  - `crates/lumina-platform/tests/windows_named_pipe_ipc.rs` — Linux-runnable tests that include
    `ipc_logic.rs` by `#[path]` and exercise it against the real shared
    `lumina_platform::ipc::IpcRequest` type.
- **Behavior:**
  - Per-user pipe name derived from the current user SID (`\\.\pipe\lumina-player-<SID>`;
    fallback `USERDOMAIN\USERNAME` encoding when the token lookup fails; deterministic FNV-1a
    fallback only for over-length identities), so different users/sessions do not collide and no
    filesystem/global lock file is needed. `LUMINA_PIPE` overrides the pipe path (bare name or
    full `\\.\pipe\...`).
  - Primary creates the first instance with `FILE_FLAG_FIRST_PIPE_INSTANCE` for atomic
    single-instance election, applies an owner-only DACL (`D:P(A;;GA;;;<SID>)` via SDDL when the
    SID is available), and serves clients with byte-mode overlapped I/O (1500 ms per-client
    read/write timeout, 64 concurrent client cap, `FlushFileBuffers` before disconnect,
    `PIPE_REJECT_REMOTE_CLIENTS`).
  - Secondaries forward `IpcRequest` as one newline-terminated JSON line and parse `OK` /
    `ERR <message>` exactly like the Unix transport (including error-reply newline sanitizing
    and 64 KiB request-line bound). Connect failures map missing/broken pipes to
    `IpcError::NotRunning`, transient `ERROR_PIPE_BUSY` to a bounded `WaitNamedPipeW` retry, and
    other failures to `IpcError::Io`; `ERROR_ACCESS_DENIED` is not treated as `NotRunning`.
  - Stale-pipe handling: Windows named pipes disappear when their last server handle closes
    (no socket file to unlink); if first-instance creation races a disappearing pipe the bind
    probes once and retries. A reachable, busy or protected existing pipe returns
    `IpcError::AlreadyRunning` instead of starting a second primary.
  - `LUMINA_NO_IPC` (non-empty and not `0`) disables the default `bind`, `bind_with_handler`,
    `is_running` and `send_request` entry points (explicit `*_at` helpers bypass it for tests).
  - Launch-only flags (`--hwdec`, `--software-render`) are rejected defensively by the
    `bind_with_handler`/handler wrapper with the same message as `lumina-app`, reflected as
    `ERR ...`; the queue-mode `bind`/`bind_at(..., None)` remains protocol-neutral like Unix.
  - Shared `IpcError` variants (`Io`, `NotRunning`, `AlreadyRunning`, `Protocol`, `Rejected`,
    `Spawn`) are preserved; `main.rs` can switch to the module by re-export alone.
- **Requested `windows-sys` target dependency (Compass):** `version = "0.61.2"` (matching the
  resolved version already in `Cargo.lock` and the open `item52` Windows branch) with features
  `Win32_Foundation`, `Win32_Security`, `Win32_Security_Authorization`,
  `Win32_Storage_FileSystem`, `Win32_System_IO`, `Win32_System_Pipes`, `Win32_System_Threading`.
  No new dependency version is introduced; only the target dependency entry/lockfile package
  dependency list changes (Helm approval for manifest/lockfile edit).

### Platform and application code

- `lumina-platform` has no Windows modules wired into the crate yet. Linux desktop modules
  (`inhibit`, `mpris`, `niri`, `window`, `notify_desktop`, `tray`, `watcher`) are gated to Linux
  desktop; other targets compile fallback stubs:
  - `PlatformBridge` starts with only the command channel (no SMTC/media keys, tray,
    notifications, idle inhibitor or library watcher).
  - `set_always_on_top` returns `AlwaysOnTopOutcome::Unsupported(...)`.
  - `power::{suspend, lock_screen}` return a clean `PlatformError::Other` unsupported error.
  - `dialog.rs` uses `rfd`, which supports native Windows dialogs (still to be verified on a
    Windows device).
- `ipc.rs` keeps the shared `IpcRequest`/`IpcError` protocol on all targets, but the transport is
  `#[cfg(unix)]`. The `#[cfg(not(unix))]` stub has an `IpcServer` whose bind methods return
  `Unsupported` and `is_running() == false` / `send_request() == Err(NotRunning)`, so
  `lumina-app` currently starts without single-instance forwarding. W3 adds the Windows
  named-pipe implementation under `crates/lumina-platform/src/windows/**` (merged in PR #24); it is
  not active in the crate until Compass merges wiring request 5 below
  (`ethanffu/item52-win-ipc-wiring`, Item 52 part-d).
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

The merged foundation (PR #16) and the merged W3 PR (#24) added **only new files** in Rudder-owned
paths. No existing shared file, Cargo manifest, workflow, or Linux packaging file was modified.
This checklist PR edits only `docs/WINDOWS.md`.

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
- No new Cargo dependencies are added directly by this PR; the `windows-sys = "0.61.2"` target
  dependency required for W3 is requested from Compass in request 5 below (the version/checksum
  is already in `Cargo.lock`).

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

> The checked Linux results below were recorded for the merged PR #24 W3 branch. This docs-only
> checklist PR changes only `docs/WINDOWS.md` and does not re-run the Rust test suite.

### Linux-verifiable (run for PR #24)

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
- **W3 named-pipe IPC (this PR):**
  - [x] `cargo fmt --all -- --check` and `git diff --check`.
  - [x] `cargo test -p lumina-platform --test windows_named_pipe_ipc` (10 pure-logic tests pass
    on Linux: wire JSON/OK/ERR framing, launch-flag rejection, `LUMINA_NO_IPC`, SID/override pipe
    naming, bounded line handling, connect/probe/bind error classification).
  - [x] `cargo test -p lumina-platform --lib` (existing shared protocol tests still pass).
  - [x] Offline Windows target typecheck of the W3 module plus a scratch crate mirroring the
    requested Compass wiring/delegation against `windows-sys 0.61.2` with exactly the requested
    features (`cargo check --target x86_64-pc-windows-msvc`, plus
    `cargo clippy --target x86_64-pc-windows-msvc -- -D warnings`); this is a local typecheck
    only, not a substitute for the Windows CI job/runtime.
  - [ ] Windows named-pipe behavior (bind/forward, concurrency/cap, timeouts, DACL, stale/busy
    pipes, shutdown) remains **UNVERIFIED** until Compass wiring lands and a Windows runner/device
    exercises it.
- [ ] Any Linux workspace check beyond fmt/tests is unchanged by this W3 addition (no shared
  Rust/Cargo/CI edits); full Linux Validation remains on CI/main.

### Windows runner/device-only (NOT yet run — treat as UNVERIFIED)

- [ ] Compass's `Windows compile check` job (`cargo check --workspace --all-targets --locked` on
  `windows-latest`, from merged `cross-platform.yml`) compiles the W3 module after wiring request 5
  lands; record the post-wiring result on the W3 PR. (The job passed at PR #24 head `0bb74aa`
  while the module was still unwired, so that pass did not typecheck W3.) `cargo check` does not
  link, so it does not prove libmpv import-library provisioning.
- [ ] Windows named-pipe IPC test run on a Windows host once wired: bind/forward/secondary
  round trip (including `--enqueue`), handler `ERR` reflection, launch-flag rejection via
  `bind_with_handler`, `LUMINA_NO_IPC` standalone behavior, concurrent clients/stalled-client
  timeout/busy rejection, pipe DACL and per-user name isolation, second-instance
  `AlreadyRunning`, stale/busy pipe connect classification, and shutdown cleanup. Add Rust
  device tests under `crates/lumina-platform/tests/windows_*.rs` if the runner can run them.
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
- [ ] Windows-only follow-ups once implemented: named-pipe single-instance forwarding (W3 code
  above, pending Compass wiring; verify including `--enqueue` and launch-flag rejection),
  `libmpv` C-locale behavior, audio-visualizer behavior (currently Unix FIFO-only stub),
  SMTC/media keys, tray, notifications, idle inhibit (`SetThreadExecutionState`), power
  suspend/lock, always-on-top, file dialogs, path/URI fixes and process-tree termination.

## Exact shared-change requests

Requested via Helm from Compass unless noted; no shared files are modified in this PR.

### 1. Windows compile-check job (Compass — merged, PR #14 on `main`)

- **File:** `.github/workflows/cross-platform.yml`.
- **Status:** merged; `Windows compile check` (`windows-latest`) and `macOS compile check`
  (`macos-15`) both run `cargo check --workspace --all-targets --locked`. No action needed here;
  W3 relies on this job once the wiring below lands. No libmpv link is required for `cargo check`;
  a follow-up Windows build job that links libmpv should wait for an approved pinned provision
  step.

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

- **Status:** Compass PR #22 (`ethanffu/item52-windows-shared`) is open but not merged at this
  branch's base (`868bbf0`); W3 does not add tests that depend on those unmerged helpers.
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

- **Status:** covered by Compass PR #22 (`ethanffu/item52-windows-shared`, open, not merged at
  this branch's base); no W3 tests depend on it.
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

### 5. Wire the W3 named-pipe IPC module (Compass; Helm approves target dependency)

- **Status:** W3 module code is merged on `main` (PR #24) under
  `crates/lumina-platform/src/windows/**`; shared files were untouched by that PR. Compass's Item 52
  part-d wiring PR #25 (`ethanffu/item52-win-ipc-wiring`, open, not merged at this branch's base
  `be31bc6`) applies the following minimal wiring so the module is compiled and `lumina-app` uses it
  instead of the no-transport stub. Phase A (post-wiring Windows compile check) starts when it
  merges.
- **`crates/lumina-platform/Cargo.toml` (target dependency; `Cargo.lock` already resolves
  `windows-sys 0.61.2`):**
  ```toml
  [target.'cfg(target_os = "windows")'.dependencies]
  windows-sys = { version = "0.61.2", features = [
      "Win32_Foundation",
      "Win32_Security",
      "Win32_Security_Authorization",
      "Win32_Storage_FileSystem",
      "Win32_System_IO",
      "Win32_System_Pipes",
      "Win32_System_Threading",
  ] }
  ```
- **`crates/lumina-platform/src/lib.rs`:**
  ```rust
  #[cfg(target_os = "windows")]
  pub mod windows;
  ```
- **`crates/lumina-platform/src/ipc.rs` (replace the `#[cfg(not(unix))]` stub gates so Windows
  uses the new module; keep the stub for any remaining non-Unix/non-Windows target):**
  ```rust
  #[cfg(not(any(unix, target_os = "windows")))]
  mod stub {
      // ... existing no-transport stub unchanged ...
  }

  #[cfg(not(any(unix, target_os = "windows")))]
  pub use stub::{IpcServer, is_running, send_request};

  #[cfg(target_os = "windows")]
  pub use crate::windows::ipc::{IpcServer, is_running, send_request};
  ```
  (`IpcError` and `IpcRequest` stay defined in `ipc.rs`; the Windows module imports them from
  `crate::ipc`. `lumina-app/src/main.rs` needs no changes: it already calls
  `IpcServer::bind_with_handler`, `ipc::is_running`, `ipc::send_request`, honors
  `LUMINA_NO_IPC`, and rejects launch flags in its handler; the Windows module also enforces the
  flag rejection defensively and mirrors the message.)
- **Why:** `main.rs` imports `lumina_platform::ipc::{self, IpcRequest, IpcServer}` unconditionally;
  without the re-export Windows still compiles the stub and silently loses single-instance
  forwarding. SMTC, tray, notifications, idle-inhibit and power modules can reuse the same
  `#[cfg(target_os = "windows")] pub mod windows;` declaration later; Rudder supplies pure-logic
  helpers and module code/tests in owned paths. The `LUMINA_PIPE` override (`\\.\pipe\...`) is
  available for isolated device testing/portable setups.
- **Actual CI state at PR #24:** `Format, lint and test`, `Windows compile check` and
  `macOS compile check` all passed at head `0bb74aa`, but `Windows compile check` did not compile
  the W3 module because the module declaration/re-export/dependency wiring is not on the branch
  yet; it will exercise the module only after the snippets above land. A local offline
  Windows-target scratch typecheck of the W3 module plus this exact wiring against
  `windows-sys 0.61.2` passed `cargo check` and `cargo clippy -- -D warnings`.

## W3 Windows device validation (Phase A/B/C)

### Phase A — post-wiring Windows compile check

- [ ] When Compass's Item 52 part-d wiring PR #25 (`ethanffu/item52-win-ipc-wiring`) merges, the
  existing `Windows compile check` job (`cargo check --workspace --all-targets --locked` on
  `windows-latest`) compiles the active W3 module instead of the stub. Confirm the job actually
  typechecks `crates/lumina-platform/src/windows/**` and record the result. **UNVERIFIED**: wiring
  PR #25 is open and not merged at base `be31bc6`.

### Phase B — automated Windows test job (approved; to be added by Compass)

- [ ] Approved `windows-test` job (Helm/Compass-owned change to
  `.github/workflows/cross-platform.yml`, not added by this docs PR; Compass adds it once wiring PR
  #25 and `crates/lumina-platform/tests/windows_named_pipe_ipc_win.rs` are merged): runs
  `cargo test -p lumina-platform --tests --locked` on a Windows runner and includes
  `crates/lumina-platform/tests/windows_named_pipe_ipc_win.rs` (Windows-only integration tests for
  bind/forward, `--enqueue`, launch-flag rejection, `LUMINA_NO_IPC`, concurrent clients/timeouts,
  per-user naming/DACL, busy/stale pipe classification and shutdown cleanup). Status: **approved
  by the owner; job not added yet**. The Linux-runnable pure-logic suite
  `crates/lumina-platform/tests/windows_named_pipe_ipc.rs` remains separate and already runs on
  Linux.

### Phase C — manual Windows 10/11 device validation checklist (UNVERIFIED)

These items cannot be verified on a hosted Windows runner and require a human on a real Windows
10/11 host (ideally one standalone VM and one domain-joined machine). Leave every box unchecked
until a person records the result, with OS build, session type and test commit. Use isolated temp
config/data dirs (`LUMINA_CONFIG_DIR`, `LUMINA_DATA_DIR`) unless a test explicitly requires the
default user profile.

#### Cross-user and cross-session DACL isolation

- [ ] While the primary runs, inspect the pipe DACL for `\\.\pipe\lumina-player-<SID>` (for
  example with Sysinternals AccessChk/PipeList or PowerShell security-descriptor tooling): only the
  owning user SID has access (`D:P(A;;GA;;;<SID>)`), with no broad Users/Authenticated
  Users/Everyone ACE; remote clients are rejected by `PIPE_REJECT_REMOTE_CLIENTS`.
- [ ] From a second Windows user account on the same machine, launching `lumina-player.exe` does
  not connect to or interfere with the first user's pipe; each user binds an independent
  `\\.\pipe\lumina-player-<SID>` primary (verify two distinct pipes exist and both instances work).
- [ ] Multi-session/RDP and fast-user-switch: with a primary in session A, sign in/RDP into session
  B (same and different user); forwarding stays per-user/per-session, there are no cross-session
  forwards, access-denied failures, or hangs, and switching back to session A preserves its
  instance and responsiveness.
- [ ] Elevated vs non-elevated same user (if applicable): document whether UAC elevation produces
  a separate pipe/instance or shares the existing one, and whether that is acceptable.
- [ ] Access-denied/busy pipe behavior: a pipe the current process cannot open
  (`ERROR_ACCESS_DENIED`) is not classified as `NotRunning` and does not silently start a second
  primary; record the observed error surface.

#### Real application end-to-end

Build `lumina-player.exe` with `libmpv-2.dll` provisioned and use isolated temp config/data dirs.

- [ ] Launch the primary, then launch a second `lumina-player.exe` with the same temp config dir
  and one local media path; the second process forwards to the first (opens/plays the media or
  queues according to mode) and exits; the primary window/UI reflects the request.
- [ ] `--enqueue` second launch appends the media path(s) to the queue without interrupting current
  playback; verify both a path-bearing and path-less secondary invocation.
- [ ] A secondary `--hwdec <value>` or `--software-render` is rejected with the matching message
  (non-zero exit, no silent drop): `cannot apply --hwdec while another Lumina Player instance is
  running; quit it and start lumina-player with the flag again` (and the corresponding
  `--software-render` / `--hwdec and --software-render` wording). With no primary running, the same
  flags are accepted and applied normally.
- [ ] `LUMINA_NO_IPC=1` on a second launch allows a second independent instance/window with the same
  config dir; confirm `LUMINA_NO_IPC=0` and empty do not disable IPC, and that forwarding and
  launch-flag rejection are both bypassed while IPC is disabled.
- [ ] Kill the primary (graceful close and hard kill via Task Manager/`TerminateProcess`), then
  relaunch: the new primary binds cleanly without a stale-pipe or `AlreadyRunning` error and opens
  its CLI media arguments.
- [ ] While the primary runs, `\\.\pipe\lumina-player-<SID>` exists; after exit (graceful and
  forced) the pipe disappears and no longer accepts connections, with no leftover process holding
  it.
- [ ] `LUMINA_PIPE` override: a bare name (`LUMINA_PIPE=lumina-test-pipe`) and the full form
  (`LUMINA_PIPE=\\.\pipe\lumina-test-pipe`) resolve to the same pipe across both processes and
  forward correctly; an override isolates the instance from other users/instances; invalid values
  (empty, path containing `\` or `/` not under `\\.\pipe\`, non-ASCII, over 256 chars) fail with a
  clear error.
- [ ] Pipe-name derivation matches `\\.\pipe\lumina-player-<SID>` for the current user; document
  whether SID lookup succeeded or the `USERDOMAIN\USERNAME` fallback (including deterministic
  hashed over-length fallback) was used.

#### Environment interactions

- [ ] AV/EDR and firewall policy (Microsoft Defender, third-party EDR, Windows Firewall/AppLocker
  named-pipe rules): pipe creation/connection is not blocked or unexpectedly delayed; if policy
  blocks it, the app surfaces a clear failure and does not silently degrade into duplicate
  primaries. Record observed product/policy versions.
- [ ] Non-ASCII username/domain (for example accented or CJK user/domain names): SID lookup works;
  the `USERDOMAIN\USERNAME` fallback path encodes a valid ASCII pipe name consistently across
  processes and forwarding succeeds; note whether the fallback was actually exercised.
- [ ] Sandboxed/service contexts (restricted token, AppContainer/sandbox, Windows service/session
  0): document whether bind/forward works, falls back, or returns an explicit error, and confirm it
  does not hang or leave a broken primary.
- [ ] Pre-existing/foreign pipe with the same name (`\\.\pipe\lumina-player-<SID>` or a
  `LUMINA_PIPE` name) is treated as `AlreadyRunning`/busy/protected rather than silently bypassed;
  pipe-squatting and namespace-quota behavior are recorded.

#### Long-running stability

- [ ] Many launch/exit cycles (for example 100+ sequential secondary launches mixing media paths,
  `--enqueue`, and empty invocations) against one primary: forwarding stays responsive and there is
  no handle/thread/GDI leak or stuck process.
- [ ] Concurrent secondary bursts (for example 16-64+ simultaneous launches, including beyond the
  64-client cap) against a primary with realistic UI handler latency (large library/media open):
  requests succeed or fail cleanly with no panic/deadlock, the cap/timeout behavior matches the
  design, and the UI stays responsive.
- [ ] Shutdown during active client I/O: exit/close the primary while secondaries are connecting or
  reading replies; there is no hang/panic, clients exit with a clear error/`NotRunning`, and a
  relaunch binds cleanly.
- [ ] Stale pipe after hard process termination (Task Manager kill/`TerminateProcess`) followed by
  immediate relaunch and a concurrent relaunch race: the bind probe/retry works, no stale pipe
  persists, and two primaries never coexist.
- [ ] Sustained background run (for example 24h+ idle with periodic single-instance pings): the
  pipe remains reachable, resources stay bounded, and it disappears after exit.

## Proposed next Windows task

After Compass merges wiring request 5 (Item 52 part-d, PR #25), run Phase A (confirm the Windows
compile check typechecks the active W3 module) and add the approved Phase B `windows-test`
automated job once PR #25 and `crates/lumina-platform/tests/windows_named_pipe_ipc_win.rs` are
merged. Phase C (the manual Windows 10/11 device checklist above) then validates DACL and
multi-session isolation, real end-to-end app forwarding, environment interactions and long-running
stability, followed by wiring the remaining `lumina-platform` Windows modules (SMTC/media keys,
tray/notifications, idle inhibit, power, always-on-top, watcher) behind the same `pub mod windows;`
declaration and a Windows runner job that builds with a pinned libmpv provision and runs the
portable zip/NSIS smoke checklist.
