# Windows packaging (draft)

Status: **DRAFT / UNVERIFIED ON WINDOWS** — unsigned pilot foundation. No downloads, secrets,
signing, update channels, release workflow or artifact upload are included. Nothing here is wired
into Cargo or CI yet; see [`docs/WINDOWS.md`](../../docs/WINDOWS.md) for the current Windows state,
ownership boundaries, verification checklist and shared-change requests.

## Files

| File | Purpose |
| :--- | :--- |
| `stage-windows-portable.sh` | Stages `Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}` and writes `Lumina_Player-<version>-win64-portable.zip` under `dist/windows/`. Refuses non-PE inputs and missing/unpinned runtime input; never downloads. |
| `lumina-player.nsi` | NSIS 3 per-user installer template (HKCU `%LOCALAPPDATA%\Programs\Lumina Player`, Start Menu shortcuts, Add/Remove Programs entry, uninstaller). Unsigned draft. |
| `libmpv-provisioning.md` | Build-time import library and runtime `libmpv-2.dll` provisioning options (shinchiro/mpv-dev vs MSYS2) with placeholder commands. |
| `external-tools.md` | Optional ffmpeg / yt-dlp provisioning and current app detection behavior. |

Windows resources (manifest, `.rc`, generated `.ico`) live in
[`assets/windows/`](../../assets/windows/README.md).

## Format choice for the pilot: portable zip + NSIS (MSI deferred)

The pilot ships two coarse forms:

1. **Portable zip** for users and smoke testing who do not want an installer. The staging script
   produces a fixed folder layout next to the executable so `libmpv-2.dll` is always resolved
   without touching global `PATH`.
2. **NSIS 3 installer (`.exe`)** for a normal Start Menu/uninstall experience.

**Why NSIS first rather than MSI (WiX):**

- Per-user install into `%LOCALAPPDATA%\Programs\Lumina Player` without elevation fits the current
  no-service, no-driver, user-level desktop app and avoids testing UAC/elevation edge cases for the
  first pilot.
- One small script with Unicode UI, shortcut creation and uninstall registry entries; easy to
  review and iterate while the Windows build/payload is still changing. No extra .NET SDK/WiX
  tool restore is needed beyond NSIS itself.
- The staging directory produced by `stage-windows-portable.sh` is the single payload input for
  both formats, so the portable zip and installer cannot drift apart.

**When to add MSI (WiX v4) instead/later:** once enterprise/group-policy deployment, per-machine
installs, MSI repair/patching guarantees or winget MSI integration are required. An MSI needs
explicit upgrade codes, component GUID discipline and a Windows runner with the WiX toolset; those
are deliberately out of scope for this unsigned pilot draft. If MSI becomes the release format,
keep the same staged payload and switch/add the installer template rather than duplicating staging
logic. Note that NSIS and MSI are not mutually exclusive; winget can consume either installer.

## Draft flow (manual on Windows runner/device)

All placeholder paths/versions must be replaced and verified on Windows first.

```powershell
# 1. Build the executable with libmpv import-library paths configured
#    (see libmpv-provisioning.md; example with shinchiro/mpv-dev):
$env:RUSTFLAGS = "-L native=C:/deps/mpv/<RELEASE>/lib"
cargo build --release --locked -p lumina-app --bin lumina-player

# 2. Stage the portable payload and zip it (Git Bash; set MPV DLL path explicitly)
$env:LUMINA_MPV_DLL = "C:/deps/mpv/<RELEASE>/libmpv-2.dll"
bash packaging/windows/stage-windows-portable.sh
# outputs:
#   dist/windows/stage/Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}
#   dist/windows/Lumina_Player-0.1.0-win64-portable.zip

# 3. Build the draft NSIS installer (NSIS 3.x on PATH; run from repo root)
makensis /DAPP_VERSION=0.1.0 packaging\windows\lumina-player.nsi
# output (unsigned): dist/windows/Lumina_Player-0.1.0-win64-setup.exe
```

`stage-windows-portable.sh` accepts environment overrides: `LUMINA_BIN`, `LUMINA_MPV_DLL`
(required), `LUMINA_LICENSE`, `LUMINA_NOTICE`, `DIST_DIR`, `VERSION`. `lumina-player.nsi` accepts
`/DAPP_VERSION=...`, `/DSTAGE_DIR=...` and `/DOUT_FILE=...`; its default relative paths assume
`makensis` is run from the repository root.

### Requirements

- Windows x64 build host with Rust toolchain (MSVC or GNU, see libmpv notes), a provisioned
  `libmpv-2.dll` + import library, and GPUI/WebView/Windows build prerequisites that
  `cargo check --workspace --all-targets --locked` on `windows-latest` reveals.
- Bash + `zip` for the portable staging script (Git Bash on Windows or Linux for a cross-built
  executable); NSIS 3.x (`makensis`) for the installer. Neither tool is installed by this repo.
- Windows resource embedding (`assets/windows/lumina-player.rc`) and `windows_subsystem` are
  pending Compass-owned shared changes; until those land the executable does not carry the icon,
  manifest or version resource.

## Explicitly not included in this draft

- No code signing, certificates, secrets, timestamping, or SmartScreen reputation work.
- No release workflow, tag trigger, artifact upload, auto-updater, or winget manifest.
- No binary downloads or libmpv/ffmpeg/yt-dlp bundling scripts.
- No file associations (`.mp4` etc.) or "Open with" registry entries; add them only with an
  approved UX/uninstall design so uninstallers clean them up reliably.
- No 32-bit ARM/x86 packages; pilot target is Windows x64 (`x86_64`), to be confirmed by Compass's
  Windows compile-check job.

## Verification

Linux-verifiable and Windows-only checks are listed in [`docs/WINDOWS.md`](../../docs/WINDOWS.md).
Until a Windows runner builds, embeds the resource and runs the portable zip/NSIS installer on a
Windows 10/11 machine, treat every Windows step in this directory as **UNVERIFIED**.
