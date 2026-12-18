# libmpv provisioning for Windows (draft notes)

Status: **UNVERIFIED ON WINDOWS.** These are provisioning notes plus the pinned inputs used by
`.github/workflows/release-windows.yml`; no binaries are committed and no provisioning script
installs tools. The archive layout and SHA-256 were inspected on Linux, but generating `mpv.lib`,
linking and running the executable remain unverified on Windows until run on a Windows
runner/device.

## What the build and runtime actually need

- `crates/lumina-backend-mpv` depends on `libmpv2-sys 4.0.1`. Its build script uses pregenerated
  bindings (no bindgen/pkg-config probe) and unconditionally emits
  `cargo:rustc-link-lib=mpv`; the headers shipped in the sys crate are only needed if someone
  enables the crate's `use-bindgen` feature.
- Therefore the linker must find an import library named for `-lmpv`:
  - MSVC (`x86_64-pc-windows-msvc`): `mpv.lib`
  - GNU (`x86_64-pc-windows-gnu`): `libmpv.dll.a` (GNU import library)
- At runtime the process loads the DLL the import library points at. The Windows pilot layout
  expects **`libmpv-2.dll` next to `lumina-player.exe`** (same directory), which is what
  `packaging/windows/stage-windows-portable.sh` packages.
- Pass the native library directory through the linker search path, for example:
  ```powershell
  $env:RUSTFLAGS = "-L native=C:/deps/mpv/<RELEASE>/lib"
  cargo build --release --locked -p lumina-app --bin lumina-player
  ```
  If `libmpv2-sys` was already built with a different link configuration, rebuild it (for example
  `cargo clean -p libmpv2-sys` or use a fresh target directory). Confirm the resulting
  `target/release/lumina-player.exe` imports `libmpv-2.dll` (for example with
  `dumpbin /dependents` or `llvm-objdump -p`) on Windows.

## Option A — shinchiro/mpv-dev prebuilt archive (recommended for the pilot)

Rationale: prebuilt Windows DLLs are generally self-contained (no MinGW/MSYS2 runtime DLL chain to
audit for a portable zip), so packaging is simpler. The trade-off is that the archive must be
manually pinned and hash-verified.

### Pinned archive and provisioning helper

The release workflow (and `provision-libmpv.ps1`) pins:

- Archive: `mpv-dev-x86_64-20261210-git-afd386480c.7z` from
  `https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/`
- SHA-256: `9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5`
- Contents (verified on Linux): `include/mpv/{client,render,render_gl,stream_cb}.h`,
  `libmpv.dll.a` and `libmpv-2.dll`; there is no prebuilt MSVC `mpv.lib`.

On Windows, run the helper (requires PowerShell, 7-Zip and Visual Studio C++ build tools for
`vswhere`/`dumpbin`/`lib`):

```powershell
pwsh packaging/windows/provision-libmpv.ps1 -Destination "$env:RUNNER_TEMP\mpv"
$env:RUSTFLAGS = "-L native=$env:RUNNER_TEMP\mpv\lib"
cargo build --release --locked -p lumina-app --bin lumina-player
```

The helper verifies the archive SHA-256, extracts `libmpv-2.dll` to the destination, parses
`dumpbin /EXPORTS libmpv-2.dll` into a `.def` file and runs `lib /def:... /machine:x64 /out:mpv.lib`
to produce the `mpv.lib` import library expected by the MSVC target. **This import-library
generation is UNVERIFIED on Windows** until the workflow/local run succeeds on a Windows host.

### Manual steps (if not using the helper)

1. Download and verify the pinned archive hash before extracting, for example:
   ```powershell
   Get-FileHash .\mpv-dev-x86_64-20261210-git-afd386480c.7z -Algorithm SHA256
   ```
2. Extract it to an out-of-tree directory such as `C:\deps\mpv-<RELEASE>` using 7-Zip or an archive
   tool you already have. Confirm the extracted layout on Windows:
   ```powershell
   Get-ChildItem -Recurse C:\deps\mpv-<RELEASE> | Select-Object FullName
   ```
   The pinned archive is expected to contain `libmpv-2.dll`, headers under `include/mpv/`, and
   `libmpv.dll.a` (MinGW import library), but no MSVC `mpv.lib`.
3. Prepare the import library expected by the Rust target:
   - **MSVC:** generate `mpv.lib` from the DLL exports with a Visual Studio developer prompt:
     ```bat
     dumpbin /exports libmpv-2.dll > exports.txt
     rem create libmpv.def with "LIBRARY libmpv-2.dll" and "EXPORTS" plus each export name
     lib /def:libmpv.def /machine:x64 /out:mpv.lib
     ```
     (The helper automates this; verify the generated import library on Windows.)
   - **GNU:** use the archive's MinGW import library (`libmpv.dll.a`), or place/rename it as
     `C:\deps\mpv-<RELEASE>\lib\libmpv.dll.a`.
4. Build and stage:
   ```powershell
   $env:RUSTFLAGS = "-L native=C:/deps/mpv/<RELEASE>/lib"
   cargo build --release --locked -p lumina-app --bin lumina-player

   # From Git Bash (or WSL/Linux with a cross-built executable):
   $env:LUMINA_MPV_DLL = "C:/deps/mpv/<RELEASE>/libmpv-2.dll"
   bash packaging/windows/stage-windows-portable.sh
   ```
6. License note: libmpv/mpv and bundled codec libraries carry their own licenses (libmpv is
   LGPL-2.1-or-later; the archive may include additional third-party codec components). Keep the
   upstream license files alongside the DLL when distributing and include the project `LICENSE` and
   `NOTICE` as staged by the script. This is a packaging note, not legal sign-off.

## Option B — MSYS2 `mingw-w64-x86_64-mpv` (alternative)

Rationale: convenient package manager and a natural choice if building with the GNU Rust target or
already working in an MSYS2 environment. The trade-off is runtime DLL closure: MSYS2 builds
generally depend on MinGW runtime DLLs and many separate codec DLLs under `/mingw64/bin`, so a
portable zip must bundle or avoid that closure after auditing it.

Manual commands in an MSYS2 **MINGW64** shell (placeholder; inspect actual package contents):

```bash
pacman -S --needed mingw-w64-x86_64-mpv
pacman -Ql mingw-w64-x86_64-mpv | grep -Ei 'mpv|libmpv'
# Check whether headers/import library/pkg-config are provided and where:
find /mingw64 -maxdepth 3 -iname '*mpv*' | head -50
pkg-config --cflags --libs mpv 2>/dev/null || true
```

Then, if an import library (`libmpv.dll.a`) is present:

```bash
export RUSTFLAGS="-L native=/mingw64/lib"
export PATH="/mingw64/bin:$PATH"
cargo build --release --locked -p lumina-app --bin lumina-player
```

If the package ships `libmpv-2.dll` without an import library, generate `libmpv.dll.a` from the
DLL exports or use Option A instead. For a portable payload, audit direct and transitive DLL
dependencies (for example `objdump -p /mingw64/bin/libmpv-2.dll | grep 'DLL Name'`, or a
Windows dependency-viewer tool on a clean VM) and copy the required runtime DLLs next to
`lumina-player.exe`; do not assume `libmpv-2.dll` alone is sufficient for an MSYS2 build.

## Runtime layout reminder

The staged portable directory contains:

```text
Lumina Player/
  lumina-player.exe
  libmpv-2.dll
  LICENSE
  NOTICE
```

`ffmpeg` and `yt-dlp` are optional external tools and are not staged by default; see
[`external-tools.md`](./external-tools.md).
