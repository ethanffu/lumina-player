# Packaging

All four packages are produced by one command:

```bash
# one-time tools (user level)
cargo install cargo-deb cargo-generate-rpm

# packaging tools: appimagetool, patchelf, rsvg-convert
# host tools: cargo, readelf/ldd (binutils), dpkg-deb, makepkg + tar --zstd
# (or bsdtar) on Arch Linux
./packaging/scripts/package-all-linux.sh
```

Artifacts land in `dist/` together with `SHA256SUMS`:

On Arch Linux, install `dpkg` for package verification. The script selects
`cargo deb --variant arch` with explicit dependencies for `libmpv.so.2` because
Arch lacks Debian package ownership records. It verifies the packaged dependency
against the executable's SONAME. For Ubuntu builds use the default variant.

| Format | Tool / metadata | Artifact | Dependency strategy |
| :--- | :--- | :--- | :--- |
| `.pacman` | `packaging/arch/PKGBUILD` + `makepkg` | `lumina-player-<ver>-1-x86_64.pkg.tar.zst` | `mpv`, `vulkan-icd-loader`, `wayland`, `libxcb`, `libxkbcommon`, `fontconfig`, `freetype2`, `expat` |
| `.deb` | `[package.metadata.deb]` + `cargo deb` + `debian/postinst` / `postrm` | `lumina-player_<ver>-1_amd64.deb` | `$auto` via `dpkg-shlibdeps` from the built binary: requires `libmpv2` (`libmpv.so.2`, Ubuntu 24.04+), plus `libvulkan1`, `libwayland-client0`, `libwayland-cursor0`, `libxcb1`, `libxkbcommon0`, `libfontconfig1`, ... |
| `.rpm` | `[package.metadata.generate-rpm]` + `cargo generate-rpm` | `lumina-player-<ver>-1.x86_64.rpm` | `mpv-libs`, `vulkan-loader`, `libwayland-client`, `libwayland-cursor`, `libxcb`, `libxkbcommon`, `libxkbcommon-x11`, `fontconfig`, `freetype`, `expat` |
| `.AppImage` | `packaging/appimage/build-appimage.sh` (`patchelf` + `appimagetool`) | `Lumina_Player-<ver>-x86_64.AppImage` | Bundles `libmpv.so.2` + non-core codec libs; **never** bundles glibc, `libstdc++`, `libgcc_s`, `libGL`, `libEGL`, `libvulkan`, `libva`, `libdrm`, display-server, audio-server or font-stack host libraries |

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

Video is rendered through a headless EGL/OpenGL path (`khronos-egl` dynamically loads EGL, with a
`libGL.so.1` / `libGL.so` dynamic fallback via `libloading`). OpenGL/EGL/Mesa and the GPU drivers
(VA-API, NVDEC and Vulkan as available) must come from the host; packages intentionally do not
bundle `libGL`, `libEGL`, `libvulkan`, `libva` or `libdrm` (see the dependency strategy table
above). When EGL/OpenGL is unavailable the engine falls back to the libmpv software renderer; it
can also be forced with `LUMINA_RENDERER=sw` (or `software`) or the `--software-render` CLI flag.

### Verifying the artifacts

```bash
# .pacman contents
tar --zstd -tf dist/lumina-player-*.pkg.tar.zst

# .deb metadata + files
dpkg-deb -I dist/lumina-player_*.deb && dpkg-deb -c dist/lumina-player_*.deb

# .rpm metadata (Docker/Fedora)
docker run --rm -v "$PWD/dist:/dist:ro" fedora:latest rpm -qip /dist/lumina-player-*.rpm

# .AppImage version + bundled-library audit
dist/Lumina_Player-*.AppImage --appimage-extract-and-run --version
# extract and check that usr/lib/lumina-player contains libmpv.so.2 but none of
# libc.so* / libstdc++.so* / libgcc_s.so* / libGL* / libEGL* / libvulkan* /
# libva* / libdrm*
./packaging/docker/verify-packages.sh dist     # runs all of the above checks

# checksums
(cd dist && sha256sum -c SHA256SUMS)
```

### glibc compatibility & CI

A binary built on Arch Linux's rolling glibc is intended for local verification and Arch-based
systems. For distribution to other distributions, the GitHub Actions workflow
`.github/workflows/release-linux.yml` builds:

- `.deb` and a high-compatibility `.AppImage` on **Ubuntu 24.04** (`libmpv2` / `libmpv.so.2`),
- `.rpm` inside a **Fedora** container (matching Fedora package names),
- `.pacman` inside an **Arch Linux** container via `makepkg`,

and verifies each artifact in its target environment before uploading (and attaching to a GitHub
Release for `v*` tags). Workspace tests run in the Ubuntu 24.04 and Fedora jobs with `ffmpeg`
installed; the Arch job builds and verifies the `.pacman` package without running `cargo test`,
though `ffmpeg` is installed in the Arch build image so ffmpeg-dependent tests would not skip if a
test step is added there. `packaging/docker/` provides matching Ubuntu/Fedora builder images and a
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

The [`packaging/docker/`](../packaging/docker) directory contains matching Ubuntu 24.04 and Fedora builder images, `verify-packages.sh`, and additional cross-distribution notes. The images set `CARGO_TARGET_DIR=/tmp/lumina-target`; the Fedora image enforces the Rust MSRV (`>= 1.100`). See [`packaging/docker/README.md`](../packaging/docker/README.md) for the full guide and the packaging-tool installation notes.
