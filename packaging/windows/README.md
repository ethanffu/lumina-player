# Windows packaging (unsigned skeleton)

Status: **UNVERIFIED ON WINDOWS** — unsigned Windows x64 pilot packaging skeleton. No code
signing, certificates, secrets, update channels, winget manifests or store publishing are included.
The unsigned release workflow is in
[`.github/workflows/release-windows.yml`](../../.github/workflows/release-windows.yml) (manual
`workflow_dispatch` or `v*` tag push only); it uploads workflow artifacts and does not create or
update a GitHub Release. See [`docs/WINDOWS.md`](../../docs/WINDOWS.md) for the current Windows
state, ownership boundaries, verification checklist and shared-change requests.

## Files

| File | Purpose |
| :--- | :--- |
| `stage-windows-portable.sh` | Stages `Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}` and writes `dist/windows/Lumina_Player-<version>-win64-unsigned-portable.zip`. Refuses non-PE inputs and missing/unpinned runtime input; never downloads. |
| `lumina-player.nsi` | NSIS 3 per-user installer script (HKCU `%LOCALAPPDATA%\Programs\Lumina Player`, Start Menu shortcuts, Add/Remove Programs entry, uninstaller). Outputs `dist/windows/Lumina_Player-<version>-win64-unsigned-setup.exe`. Unsigned. |
| `lumina-player.wxs` | WiX v4/v5 per-user MSI source (`Scope="perUser"`, same staged payload, Start Menu shortcuts, ARP metadata, major upgrade). Build via `build-msi.sh`. Unsigned. |
| `build-msi.sh` | Builds the unsigned MSI with the WiX CLI (`wix build`) into `dist/windows/Lumina_Player-<version>-win64-unsigned.msi`. Requires the staged payload, icon and WiX v5 (`dotnet tool install --global wix --version 5.0.2`). |
| `check-version-parity.sh` | Verifies the Cargo workspace version matches `assets/windows/lumina-player.rc` and an optional tag (`--print-version` prints the parsed version). |
| `provision-libmpv.ps1` | Release-workflow/local helper that downloads the pinned shinchiro libmpv dev archive, verifies its SHA-256, extracts `libmpv-2.dll` and generates the MSVC `mpv.lib` import library from DLL exports with `dumpbin`/`lib`. Not run on Linux. |
| `libmpv-provisioning.md` | Build-time import library and runtime `libmpv-2.dll` provisioning options (shinchiro/mpv-dev vs MSYS2) with placeholder commands and the pinned archive used by the workflow. |
| `external-tools.md` | Optional ffmpeg / yt-dlp provisioning and current app detection behavior. |

Windows resources (`.rc`, generated `.ico`) live in
[`assets/windows/`](../../assets/windows/README.md). `assets/windows/lumina-player.ico` is used by
both `lumina-player.nsi` and `build-msi.sh`; the `.rc` (icon + `VERSIONINFO` only) is compiled by
`crates/lumina-app/build.rs`. Since PR #158 the single custom application manifest is embedded
from Compass-owned `crates/lumina-app/lumina-player-manifest.rc`/`lumina-player.manifest.xml`
with GPUI's bundled manifest link suppressed by the vendored `embed-resource` patch;
`assets/windows/lumina-player.rc` stays icon/`VERSIONINFO` only and must not embed an
`RT_MANIFEST` resource or linking fails with duplicate `MANIFEST` resource `CVT1100`/`LNK1123`.

## Formats: portable zip, NSIS installer and WiX MSI

All three formats share the staged directory produced by `stage-windows-portable.sh` as their
single payload input, so they cannot drift apart:

1. **Portable zip** for users/smoke testing who do not want an installer. The fixed folder layout
   keeps `libmpv-2.dll` next to `lumina-player.exe` without touching global `PATH`.
2. **NSIS 3 installer (`.exe`)** for a normal per-user Start Menu/uninstall experience without
   elevation (`%LOCALAPPDATA%\Programs\Lumina Player`).
3. **WiX MSI (`.msi`)** per-user package for the same payload, with `MajorUpgrade` handling and
   Start Menu/ARP metadata. NSIS and MSI are not mutually exclusive; winget can consume either
   later once publishing is approved.

**Why NSIS remains the primary installer:** per-user install into
`%LOCALAPPDATA%\Programs\Lumina Player` without elevation fits the current no-service, no-driver,
user-level desktop app and keeps the first-run path simple with no extra MSI tool restore for
normal builds. The MSI is added as an unsigned skeleton using the same staged payload so
enterprise/group-policy and winget MSI work can build on it; its install, repair, upgrade and
uninstall behavior still needs Windows validation. MSI authoring uses WiX v5 (`wix build`, `Wix`
namespace `http://wixtoolset.org/schemas/v4/wxs`) with a fixed `UpgradeCode` and explicit
component GUIDs.

## Trigger gates, artifacts and release workflow

`.github/workflows/release-windows.yml` release trigger gates are:

- `workflow_dispatch` (manual), or
- push of a version tag matching `v*`.

PR #78 validation temporarily enabled a `pull_request` trigger to run `preflight` and the
`windows` packaging job on the PR; that temporary trigger was removed before merge, so the final
workflow is gated to `workflow_dispatch`/`v*` tags only (validated on PR #78 at commit `52fbf24`).

It runs an Ubuntu preflight job (repository version parity via
`.github/scripts/check-release-versions.sh`, Windows resource parity via
`packaging/windows/check-version-parity.sh`, shell/XML/icon sanity checks, and a guard rejecting
any `RT_MANIFEST` resource in `assets/windows/lumina-player.rc` since the single custom manifest
is embedded separately from `crates/lumina-app/lumina-player-manifest.rc`/manifest XML per PR
#158), then builds on `windows-latest`:

- installs pinned NSIS 3.13 (SourceForge zip + SHA-256) and WiX CLI 5.0.2 (`dotnet tool`, pinned
  version);
- provisions libmpv from the pinned shinchiro archive via `provision-libmpv.ps1` (SHA-256
  verified) and builds `lumina-player.exe` with `RUSTFLAGS=-L native=<mpv>/lib`;
- stages the portable zip, builds the NSIS installer and builds the MSI;
- verifies artifact presence, zip contents/folder layout, PE magic (`MZ`) for the executable,
  DLL and installer, and OLE compound-document magic for the MSI, then writes `SHA256SUMS`;
- uploads the unsigned artifacts (`lumina-player-windows-x64-unsigned`, 14-day retention).

The workflow uses read-only top-level permissions and pinned action commit SHAs with version
comments, matching the repository release workflow convention. It creates/updates **no GitHub
Release** and uses no secrets, signing, certificate, store or winget publishing. Release
publication/signing is deferred until Windows validation and separate approval.

Unsigned artifact names (clearly labeled `unsigned`):

```text
dist/windows/Lumina_Player-<version>-win64-unsigned-portable.zip
dist/windows/Lumina_Player-<version>-win64-unsigned-setup.exe
dist/windows/Lumina_Player-<version>-win64-unsigned.msi
dist/windows/SHA256SUMS
```

Trigger manually after the workflow is on the default branch:

```bash
gh workflow run release-windows.yml --ref main
```

A `v<version>` tag push also runs the workflow only when the tag matches `Cargo.toml` and the
Windows resource versions; it still uploads workflow artifacts only (no release publication).

## Manual flow on Windows runner/device

All placeholder paths/versions must be replaced and verified on Windows first. Run from the
repository root (Git Bash for `stage-windows-portable.sh`, PowerShell for provisioning, NSIS
compile and optionally the MSI via Git Bash).

```powershell
# 1. Provision libmpv (pinned archive + SHA-256; generates libmpv-2.dll and lib\mpv.lib)
pwsh packaging/windows/provision-libmpv.ps1 -Destination "$env:RUNNER_TEMP\mpv"

# 2. Build the executable with the libmpv import-library path configured
$env:RUSTFLAGS = "-L native=$env:RUNNER_TEMP\mpv\lib"
cargo build --release --locked -p lumina-app --bin lumina-player

# 3. Stage the portable payload and zip it (Git Bash; point at the provisioned DLL)
$env:LUMINA_MPV_DLL = "$env:RUNNER_TEMP\mpv\libmpv-2.dll"
bash packaging/windows/stage-windows-portable.sh
# outputs:
#   dist/windows/stage/Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}
#   dist/windows/Lumina_Player-0.1.0-win64-unsigned-portable.zip

# 4. Build the unsigned NSIS installer (NSIS 3.x `makensis` on PATH)
makensis /DAPP_VERSION=0.1.0 packaging\windows\lumina-player.nsi
# output (unsigned): dist/windows/Lumina_Player-0.1.0-win64-unsigned-setup.exe

# 5. Build the unsigned MSI (WiX v5 CLI `wix` on PATH)
dotnet tool install --global wix --version 5.0.2   # once per user, if not installed
bash packaging/windows/build-msi.sh
# output (unsigned): dist/windows/Lumina_Player-0.1.0-win64-unsigned.msi
```

`stage-windows-portable.sh` accepts environment overrides: `LUMINA_BIN`, `LUMINA_MPV_DLL`
(required), `LUMINA_LICENSE`, `LUMINA_NOTICE`, `DIST_DIR`, `VERSION`. `lumina-player.nsi` accepts
`/DAPP_VERSION=...`, `/DSTAGE_DIR=...` and `/DOUT_FILE=...`; its default relative paths are
resolved against the script directory (makensis changes to the script directory by default, so
the documented invocation from the repository root works). `build-msi.sh` accepts `VERSION`, `STAGE_DIR`,
`OUT_DIR`, `OUT_FILE`, `ICON_FILE` and `WIX_BIN`. `lumina-player.wxs` defines default
`AppVersion`/`StageDir`/`IconPath` values and can also be invoked directly with `wix build`.

### Requirements

- Windows x64 build host with Rust toolchain (MSVC or GNU, see libmpv notes), a provisioned
  `libmpv-2.dll` + import library, and GPUI/WebView/Windows build prerequisites that
  `cargo check --workspace --all-targets --locked` on `windows-latest` reveals.
- Bash + `zip` (or the 7-Zip CLI as a fallback) for the portable staging script (Git Bash on
  Windows or Linux for a cross-built executable); NSIS 3.x (`makensis`) for the installer; WiX v5
  CLI (`wix`) for the MSI. Neither tool is installed by repository scripts; the release workflow
  downloads pinned NSIS and installs pinned WiX.
- Windows resource embedding (`assets/windows/lumina-player.rc`) is wired in
  `crates/lumina-app/build.rs` (PR #22); the asset script carries icon/`VERSIONINFO` only while
  PR #158 embeds the single custom manifest from
  `crates/lumina-app/lumina-player-manifest.rc`/`lumina-player.manifest.xml` (vendored
  `embed-resource` patch suppresses GPUI's bundled manifest link). Rendered resources/version
  metadata and manifest behavior still need real Windows validation.
- Windows packaging versions must be three-part `MAJOR.MINOR.PATCH`; `check-version-parity.sh`
  enforces Cargo/`.rc`/tag parity, and the NSIS/MSI version derives from the same value.

## Explicitly not included in this skeleton

- No code signing, certificates, secrets, timestamping, or SmartScreen reputation work.
- No GitHub Release creation/upload, tag-gated release publication, auto-updater, or winget
  manifest. (`release-linux.yml` retains its Linux release publication behavior unchanged.)
- No binary downloads outside the pinned libmpv/NSIS/WiX provisioning used by the release
  workflow; no ffmpeg/yt-dlp bundling scripts.
- No file associations (`.mp4` etc.) or "Open with" registry entries; add them only with an
  approved UX/uninstall design so uninstallers clean them up reliably.
- No 32-bit/ARM64 packages; pilot target is Windows x64 (`x86_64`).

## Verification

Linux-verifiable and Windows-only checks are listed in [`docs/WINDOWS.md`](../../docs/WINDOWS.md).
The hosted `windows-latest` `release-windows.yml` build/packaging job ran green on PR #78
(validation commit `52fbf24`) via a temporary `pull_request` validation trigger (removed before
merge), including libmpv
provisioning, release build/link, portable zip/NSIS/MSI builds, artifact checks and upload. Every
real Windows 10/11 device/runtime step in this directory (installed app behavior, DLL loading,
resource/manifest rendering, NSIS/MSI install/upgrade/uninstall, optional-tool provisioning and
the `workflow_dispatch`/`v*` trigger paths) remains **UNVERIFIED ON WINDOWS** until run and
recorded on a Windows 10/11 device.
