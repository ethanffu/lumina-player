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

Run a build with the checkout bind-mounted and a target directory inside the
container (the `CARGO_TARGET_DIR=/tmp/...` default in the images keeps the
checkout free of root-owned build artifacts):

```bash
# Ubuntu 24.04 .deb + .AppImage
docker run --rm -v "$PWD:/src" -w /src lumina-builder:ubuntu24 bash -lc '
  cargo build --release --locked &&
  cargo deb -p lumina-app --no-build -o dist &&
  packaging/appimage/build-appimage.sh dist
'

# Fedora .rpm
docker run --rm -v "$PWD:/src" -w /src lumina-builder:fedora bash -lc '
  cargo build --release --locked &&
  cargo generate-rpm -p crates/lumina-app -o dist
'
```

> Note: the Ubuntu image does not pre-install `cargo-deb` /
> `cargo-generate-rpm` or `appimagetool`; add them with `cargo install` and
> download `appimagetool` (or use the GitHub Actions workflow, which installs
> them on the runner).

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
- local `Lumina_Player-*.AppImage --appimage-extract-and-run --version` and the
  bundled-library excludelist audit (`libc`, `libGL`, `libEGL`, `libvulkan`,
  `libva`, `libdrm` must not be bundled)

## glibc / ABI note

Packages built on Arch Linux link the host's glibc and library sonames; they
are intended for local verification and Arch-based systems (the `.pacman`
package is native). For distribution to other distributions, build the `.deb`
and `.AppImage` on Ubuntu 22.04/24.04 and the `.rpm` on Fedora through the
GitHub Actions matrix (`.github/workflows/release-linux.yml`) or the builder
images above.
