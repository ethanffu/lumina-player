# libmpv provisioning for Windows (draft notes)

Status: **DRAFT / UNVERIFIED ON WINDOWS.** These are manual provisioning notes and placeholder
commands; no script in this repository downloads or installs libmpv, and no binaries are committed.
Run and verify every step on a Windows runner/device before relying on it.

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

1. Manually choose and download a **pinned** x86_64 dev archive from the upstream
   `shinchiro/mpv-winbuild-cmake` release assets (an `mpv-dev-x86_64-<DATE>-git-<REV>.7z`-style
   archive; verify the exact asset name and contents for the release you pick). Record the URL and
   SHA-256 in release notes / an approved future release workflow. Do not download it in this PR.
2. Verify the archive hash manually before extracting, for example:
   ```powershell
   Get-FileHash .\mpv-dev-x86_64-<RELEASE>.7z -Algorithm SHA256
   ```
3. Extract it to an out-of-tree directory such as `C:\deps\mpv-<RELEASE>` using 7-Zip or an archive
   tool you already have. Confirm the extracted layout on Windows:
   ```powershell
   Get-ChildItem -Recurse C:\deps\mpv-<RELEASE> | Select-Object FullName
   ```
   Expect the runtime DLL (`libmpv-2.dll`), headers under `include/mpv/`, and either a MSVC import
   library or a `.def`/MinGW import library. **Exact file names/locations must be confirmed from
   the extracted archive on Windows; they vary between packaging revisions.**
4. Prepare the import library expected by the Rust target:
   - **MSVC:** copy an existing `mpv.lib` into `C:\deps\mpv-<RELEASE>\lib\`, or generate it from
     the archive's module definition file (`libmpv.def` / `mpv.def`) with a Visual Studio developer
     prompt:
     ```bat
     lib /def:mpv.def /machine:x64 /out:mpv.lib
     ```
     If the archive has no `.def` file, inspect the archive / upstream docs for the import library
     or generate a `.def` from `dumpbin /exports libmpv-2.dll` (manual step; verify the generated
     import library on Windows).
   - **GNU:** use the archive's MinGW import library, or place/rename it as
     `C:\deps\mpv-<RELEASE>\lib\libmpv.dll.a`. If only a `.def` is provided, generate it in an MSYS2
     MINGW64 shell:
     ```bash
     x86_64-w64-mingw32-dlltool -k -d mpv.def -l libmpv.dll.a
     ```
   (Names in these commands are placeholders to confirm against the extracted archive.)
5. Build and stage:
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
