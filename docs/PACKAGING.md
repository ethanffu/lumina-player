# Packaging

All four Linux packages can be produced locally by one command on an x86_64 Arch Linux host:

```bash
# one-time tools (user level)
cargo install cargo-deb cargo-generate-rpm

# packaging tools: appimagetool, patchelf, rsvg-convert
# host tools: Rust >= 1.100, cargo, readelf/ldd (binutils), dpkg-deb,
# makepkg + tar --zstd (or bsdtar) on Arch Linux
./packaging/scripts/package-all-linux.sh
```

The local orchestrator, the Arch PKGBUILD and the AppImage script are x86_64-only and reject other
host architectures or binaries. Artifacts land in `dist/` together with `SHA256SUMS`:

On Arch Linux, install `dpkg` for package verification. The script selects
`cargo deb --variant arch` with explicit dependencies for `libmpv.so.2` because
Arch lacks Debian package ownership records. It verifies the packaged dependency
against the executable's SONAME. For Ubuntu builds use the default variant.

| Format | Tool / metadata | Artifact | Dependency strategy |
| :--- | :--- | :--- | :--- |
| `.pacman` | `packaging/arch/PKGBUILD` + `makepkg` | `lumina-player-<ver>-1-x86_64.pkg.tar.zst` | `mpv`, `vulkan-icd-loader`, `wayland`, `libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat`, `libglvnd`, `gcc-libs`, `glibc` |
| `.deb` | `[package.metadata.deb]` + `cargo deb` + `debian/postinst` / `postrm` | `lumina-player_<ver>-1_amd64.deb` | Default (Ubuntu) variant: `$auto` via `dpkg-shlibdeps` from the built binary (requires `libmpv2` / `libmpv.so.2`, Ubuntu 24.04+) plus explicit `libvulkan1`, `libegl1`, `libgl1`, `libwayland-client0`, `libwayland-cursor0`, `libfontconfig1`, `libfreetype6`, `libexpat1`. Local Arch variant hardcodes the full Debian dependency list including `libegl1` and `libgl1`. |
| `.rpm` | `[package.metadata.generate-rpm]` + `cargo generate-rpm` | `lumina-player-<ver>-1.x86_64.rpm` | `mpv-libs`, `vulkan-loader`, `libglvnd-egl`, `libglvnd-glx`, `libwayland-client`, `libwayland-cursor`, `libxcb`, `libxkbcommon`, `libxkbcommon-x11`, `fontconfig`, `freetype`, `expat`, `glibc`, `libgcc`, `libstdc++`. |
| `.AppImage` | `packaging/appimage/build-appimage.sh` (`patchelf` + `appimagetool`) | `Lumina_Player-<ver>-x86_64.AppImage` (x86_64-only) | Bundles `libmpv.so.2` + non-core codec libs; **never** bundles glibc, `libstdc++`, `libgcc_s`, `libGL`, `libEGL`, `libvulkan`, `libva`, `libdrm`, display-server, audio-server or font-stack host libraries |

All four package formats install the standardized desktop entry
`usr/share/applications/io.github.ethanffu.LuminaPlayer.desktop` (matching the
Wayland `app_id` and AppStream `<id>`) and include the Apache-2.0 `NOTICE`
file. The AppImage resolves its bundled libraries through `$ORIGIN`-patched
RPATHs instead of overriding `LD_LIBRARY_PATH`; the build script resolves the
release binary from `LUMINA_BIN`, then `$CARGO_TARGET_DIR/release/lumina-player`,
then `target/release/lumina-player`. AppImage bundling fails if `ldd` exits non-zero
or reports an unresolved (`not found`) dependency rather than emitting an incomplete AppImage.
The AppRun sets no AppImage-specific environment markers; it only relies on the
`$ORIGIN`-patched RPATHs described above.

### Runtime requirements

Video is rendered through a headless EGL/OpenGL path (`khronos-egl` dynamically loads `libEGL.so.1`,
with a `libGL.so.1` / `libGL.so` dynamic fallback via `libloading`). OpenGL/EGL/Mesa and the GPU
drivers (VA-API, NVDEC and Vulkan as available) must come from the host; packages intentionally do
not bundle `libGL`, `libEGL`, `libvulkan`, `libva` or `libdrm` (see the dependency strategy table
above). Because EGL/GL are loaded with `dlopen`, they are invisible to `ldd` and
`dpkg-shlibdeps`; the `.deb`, `.rpm` and `.pacman` packages therefore declare the runtime packages
below explicitly:

- **Ubuntu 24.04 / Debian:** install `libegl1` and `libgl1`. Verified against Ubuntu 24.04
  (`noble`) package metadata: `libegl1` depends on `libglvnd0` and `libegl-mesa0`, while `libgl1`
  depends on `libglvnd0` and `libglx0`, which pulls `libglx-mesa0` and the Mesa DRI drivers
  (`libgl1-mesa-dri`). Debian uses the same `libegl1` and `libgl1` package names; Debian's package
  metadata was not queried separately for this document.
- **Fedora:** install `libglvnd-egl` and `libglvnd-glx`. Verified against current Fedora
  (rawhide) package metadata: `libglvnd-egl` provides `libEGL.so.1` and requires `mesa-libEGL`,
  and `libglvnd-glx` provides `libGL.so.1` and requires `mesa-libGL` (the Mesa subpackages pull
  `mesa-dri-drivers`). Other Fedora release metadata was not checked separately.
- **Arch Linux:** `libglvnd` is declared in `packaging/arch/PKGBUILD`; it provides `libEGL.so.1`
  and `libGL.so.1` and depends on `mesa` and `opengl-driver`.

The `.deb` `Depends`, `.rpm` `Requires` and `.pacman` `depends` metadata declare the packages
listed above for their target distributions (`libegl1`/`libgl1` for Ubuntu/Debian,
`libglvnd-egl`/`libglvnd-glx` for Fedora, and `libglvnd` for Arch).

When EGL/OpenGL is unavailable the engine falls back to the libmpv software renderer; it can also
be forced with `LUMINA_RENDERER=sw` (or `software`) or the `--software-render` CLI flag.

### Platform and architecture limitations

The release workflow produces **x86_64-only** prebuilt artifacts (Debian `amd64`, RPM `x86_64`,
Pacman `x86_64`, AppImage `x86_64`); there are no ARM64 or 32-bit packages. Every release build
job verifies that it is running on `x86_64`, the AppImage script rejects non-x86_64 hosts or
binaries, and artifact verification checks the expected architecture.

| Artifact | Target platform | Limitations |
| :--- | :--- | :--- |
| `.deb` | **Ubuntu 24.04+** x86_64 | Requires `libmpv2` / `libmpv.so.2`, built on the `ubuntu-24.04` runner. Older Ubuntu releases and other Debian/Ubuntu versions are unsupported and untested. |
| `.rpm` | Current Fedora x86_64 | Built inside `fedora:latest` with current Fedora package names; the Fedora image tag is not pinned, so other Fedora versions are unverified. |
| `.pacman` | Arch Linux x86_64 | Built inside `archlinux:base-devel` via `makepkg`; rolling distribution, linked against build-time glibc and library sonames. |
| `.AppImage` | Linux x86_64 | Built on Ubuntu 24.04; the host must provide EGL/OpenGL (and optional Vulkan/VA-API) drivers. Not available for ARM64. |

**Other architectures/distributions (source-build path):** build from source after installing
Rust 1.100+ and the Linux system dependencies (see `CONTRIBUTING.md` and `packaging/docker/`):
`cargo build --release --locked`. The AppImage builder and `package-all-linux.sh` only support
x86_64 and will refuse to run on other architectures.

### Verifying the artifacts

```bash
# .pacman contents
tar --zstd -tf dist/lumina-player-*.pkg.tar.zst

# .deb metadata + files
dpkg-deb -I dist/lumina-player_*.deb && dpkg-deb -c dist/lumina-player_*.deb

# .rpm metadata (Docker/Fedora)
docker run --rm -v "$PWD/dist:/dist:ro" fedora:latest rpm -qip /dist/lumina-player-*.rpm

# .AppImage version + bundled-library audit
dist/Lumina_Player-*-x86_64.AppImage --appimage-extract-and-run --version
# extract and check that usr/lib/lumina-player contains libmpv.so.2 but none of
# libc.so* / libstdc++.so* / libgcc_s.so* / libGL* / libEGL* / libvulkan* /
# libva* / libdrm*
./packaging/docker/verify-packages.sh dist     # runs all of the above checks

# checksums
(cd dist && sha256sum -c SHA256SUMS)
```

### Linux P1 playback acceptance

The automated Linux tests and the manual acceptance checklist for the basic playback loop
(file/URL opening, transport controls, audio/subtitle track selection, settings persistence,
fullscreen and playlist) are documented in
[LINUX_P1_ACCEPTANCE.md](LINUX_P1_ACCEPTANCE.md).

### Linux P2 core-experience acceptance

The automated Linux tests and the manual desktop checklist for subtitle discovery/styling,
library scan/grid/resume, history/playlists, theme/i18n, Mini Player/background behavior and
MPRIS media session are documented in
[LINUX_P2_ACCEPTANCE.md](LINUX_P2_ACCEPTANCE.md).

### glibc compatibility & CI

A binary built on Arch Linux's rolling glibc is intended for local verification and Arch-based
systems. For distribution to other distributions, `.github/workflows/release-linux.yml`
(running on `v*` tags and `workflow_dispatch`) builds x86_64 artifacts:

- `.deb` (Ubuntu 24.04 target) and a high-compatibility `.AppImage` on **Ubuntu 24.04**
  (`ubuntu-24.04` runner, `libmpv2` / `libmpv.so.2`),
- `.rpm` inside a **Fedora** container (`fedora:latest`, matching current Fedora package names),
- `.pacman` inside an **Arch Linux** container (`archlinux:base-devel`) via `makepkg`,

and verifies each artifact in its target environment before uploading (and attaching to a GitHub
Release for `v*` tags, together with release notes documenting the x86_64/Ubuntu 24.04+
limitations and a `SHA256SUMS` file; manual `workflow_dispatch` runs upload workflow artifacts
only). Workspace tests run in the Ubuntu 24.04 and Fedora jobs with `ffmpeg` (Ubuntu) /
`ffmpeg-free` (Fedora) installed; the Arch job builds and verifies the `.pacman` package without
running `cargo test`, though `ffmpeg` is installed in the Arch build image so ffmpeg-dependent
tests would not skip if a test step is added there.

All release jobs require Rust >= 1.100 (the workspace MSRV): the preflight and Ubuntu jobs install
current stable via `dtolnay/rust-toolchain` and fail if `rustc` is older than 1.100, while the
Fedora and Arch jobs install current stable via rustup and enforce the same `>= 1.100` check.

Release workflow build inputs (kept in sync with `.github/workflows/release-linux.yml`):

- **Preflight** (`ubuntu-24.04`): `build-essential pkg-config clang libclang-dev libmpv-dev
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxcb-render0-dev
  libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev libfontconfig1-dev libfreetype-dev
  libexpat1-dev libvulkan-dev libegl1-mesa-dev libgl1-mesa-dev desktop-file-utils appstream`;
  runs formatting, Clippy, desktop-entry/AppStream validation and release-version parity.
- **Ubuntu 24.04 build** (`ubuntu-24.04`): the same Ubuntu development packages plus `libegl1
  libgl1 ffmpeg librsvg2-bin file patchelf curl dpkg-dev`, `cargo-deb`, and SHA-256-pinned
  appimagetool 1.9.1 installed in `$RUNNER_TEMP/appimagetool`.
- **Fedora build** (`fedora:latest` container): `gcc gcc-c++ clang pkgconf-pkg-config mpv-devel
  wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel fontconfig-devel
  freetype-devel expat-devel vulkan-loader-devel mesa-libEGL-devel mesa-libGL-devel libglvnd-egl
  libglvnd-glx librsvg2-tools patchelf ffmpeg-free dbus-daemon rpm-build tar gzip which curl`,
  rustup stable, and `cargo-generate-rpm`.
- **Arch build** (`archlinux:base-devel` container): `git rustup mpv wayland libxcb libxkbcommon
  fontconfig freetype2 expat vulkan-icd-loader libglvnd clang pkgconf patchelf curl ffmpeg`,
  rustup stable as the `builder` user, and `makepkg`.

`packaging/docker/` provides matching x86_64 Ubuntu 24.04 and Fedora builder images and a
`verify-packages.sh` helper for local use.

### License compliance

Lumina Player is Apache-2.0. Every package installs the Apache-2.0 `LICENSE`
and `NOTICE` files. The `.deb`, `.rpm` and `.pacman` packages dynamically link
the distribution's `libmpv.so.2` shared library (`libmpv2` on Ubuntu 24.04+,
resolved by `dpkg-shlibdeps` for `.deb` packages) under LGPL-2.1-or-later. The
AppImage bundles `libmpv.so.2` and its non-core codec dependencies as separate
shared libraries under `usr/lib/lumina-player` together with `NOTICE` and
license notices (`usr/share/doc/lumina-player/THIRD-PARTY.md`).

## Docker helpers

The [`packaging/docker/`](../packaging/docker) directory contains matching x86_64 Ubuntu 24.04 and
Fedora builder images, `verify-packages.sh`, and additional cross-distribution notes. The images
set `CARGO_TARGET_DIR=/tmp/lumina-target`; the Fedora image enforces the Rust MSRV (`>= 1.100`).
See [`packaging/docker/README.md`](../packaging/docker/README.md) for the full guide and the
packaging-tool installation notes.
