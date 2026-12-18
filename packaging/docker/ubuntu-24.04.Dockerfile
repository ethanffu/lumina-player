# LTS Ubuntu 24.04 x86_64 builder for Lumina Player (.deb + high-compatibility
# .AppImage). The resulting .deb targets Ubuntu 24.04+ only (libmpv2/libmpv.so.2)
# and the AppImage is x86_64-only.
#
# Build the image:
#   docker build -f packaging/docker/ubuntu-24.04.Dockerfile -t lumina-builder:ubuntu24 .
# Build packages from a checkout (CARGO_TARGET_DIR is preset to
# /tmp/lumina-target so artifacts stay outside the bind-mounted checkout;
# packaging/appimage/build-appimage.sh and cargo build both honor it):
#   docker run --rm -v "$PWD:/src" -w /src lumina-builder:ubuntu24 bash -lc '
#     cargo install --locked cargo-deb &&
#     cargo build --release --locked &&
#     cargo deb -p lumina-app --no-build -o dist &&
#     packaging/appimage/build-appimage.sh dist
#   '
# appimagetool is not pre-installed; see packaging/docker/README.md.
#
# Binaries produced on an LTS distribution link an older glibc and are the
# recommended artifacts for distribution to other machines.

FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    CARGO_TARGET_DIR=/tmp/lumina-target \
    PATH=/usr/local/cargo/bin:$PATH

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl git pkg-config clang libclang-dev \
        libmpv-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev \
        libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcb-xkb-dev \
        libfontconfig1-dev libfreetype-dev libexpat1-dev libvulkan-dev \
        libegl1-mesa-dev libgl1-mesa-dev libegl1 libgl1 mesa-vulkan-drivers \
        librsvg2-bin file patchelf fakeroot dpkg-dev rpm \
    && rm -rf /var/lib/apt/lists/*

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain stable

WORKDIR /src
