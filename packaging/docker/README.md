# Cross-distribution Docker helpers

These helpers complement `packaging/scripts/package-all-linux.sh` for building
and verifying packages on LTS distributions (older glibc, matching sonames).

## Builder images

```bash
# Ubuntu 24.04: .deb + portable .AppImage (and .rpm/.pacman metadata check)
docker build -f packaging/docker/ubuntu-24.04.Dockerfile -t lumina-builder:ubuntu24 .

# Fedora: .rpm with Fedora package names (mpv-libs, vulkan-loader, ...)
docker build -f packaging/docker/fedora.Dockerfile -t lumina-builder:fedora .
```

Run a build with the checkout bind-mounted. Both images set
`CARGO_TARGET_DIR=/tmp/lumina-target` so build artifacts stay outside the
bind-mounted checkout; `packaging/appimage/build-appimage.sh` and
`packaging/scripts/package-all-linux.sh` both honor `CARGO_TARGET_DIR` (the
AppImage script also accepts `LUMINA_BIN` as an explicit override):

```bash
# Ubuntu 24.04 .deb + .AppImage
docker run --rm -v "$PWD:/src" -w /src lumina-builder:ubuntu24 bash -lc '
  cargo install --locked cargo-deb &&
  cargo build --release --locked &&
  cargo deb -p lumina-app --no-build -o dist &&
  packaging/appimage/build-appimage.sh dist
'

# Fedora .rpm
docker run --rm -v "$PWD:/src" -w /src lumina-builder:fedora bash -lc '
  cargo install --locked cargo-generate-rpm &&
  cargo build --release --locked &&
  cargo generate-rpm -p crates/lumina-app -o dist
'
```

> Note: neither image pre-installs `cargo-deb`, `cargo-generate-rpm` or
> `appimagetool`; install the cargo subcommands with `cargo install --locked`
> inside the container (or mount them from the host), and download/extract
> `appimagetool` or set `APPIMAGETOOL` to an existing binary (or use the
> GitHub Actions workflow, which installs the tools on the runner). The
> images provide the system build and packaging prerequisites (`patchelf`,
> `rsvg-convert`, `fakeroot`, `dpkg-dev`, `rpm` on Ubuntu; `rpm-build`,
> `patchelf`, `librsvg2-tools`, `tar`, `gzip` on Fedora).

## Structure / metadata verification

`verify-packages.sh` checks the built artifacts with cross-distribution
containers. It requires a running Docker daemon:

```bash
./packaging/scripts/package-all-linux.sh
./packaging/docker/verify-packages.sh dist
```

It runs:

- `fedora:latest` – `rpm -qip`, `rpm -qlp`, `rpm -qpR` on the `.rpm`
- `ubuntu:24.04` – `dpkg-deb -I`, `dpkg-deb -c` on the `.deb`
- local tar listing of the `.pacman` archive
- local `Lumina_Player-*.AppImage --appimage-extract-and-run --version` plus
  checks that the standardized desktop entry, AppStream metadata and `NOTICE`
  are present, and the bundled-library excludelist audit (`libc`, `libGL`,
  `libEGL`, `libvulkan`, `libva`, `libdrm`, `libstdc++`, `libgcc_s` must not be
  bundled, including versioned SONAMEs)

## glibc / ABI note

Packages built on Arch Linux link the host's glibc and library sonames; they
are intended for local verification and Arch-based systems (the `.pacman`
package is native). For distribution to other distributions, build the `.deb`
and `.AppImage` on Ubuntu 24.04 and the `.rpm` on Fedora through the
GitHub Actions matrix (`.github/workflows/release-linux.yml`) or the builder
images above.
