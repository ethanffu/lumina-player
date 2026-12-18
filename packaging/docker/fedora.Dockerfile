# Fedora x86_64 builder for Lumina Player (.rpm on the target distribution).
# Requires Rust >= 1.100 (the workspace MSRV in Cargo.toml); the image installs
# the current stable toolchain through rustup and fails the build if rustc is
# older than 1.100.
#
# Build the image:
#   docker build -f packaging/docker/fedora.Dockerfile -t lumina-builder:fedora .
# Build the RPM from a checkout (CARGO_TARGET_DIR is preset to
# /tmp/lumina-target so artifacts stay outside the bind mount):
#   docker run --rm -v "$PWD:/src" -w /src lumina-builder:fedora \
#       bash -lc 'cargo install --locked cargo-generate-rpm &&
#                 cargo build --release --locked &&
#                 cargo generate-rpm -p crates/lumina-app -o dist'
#
# Building on Fedora ensures the RPM's soname requirements match Fedora's
# package names (mpv-libs, vulkan-loader, libwayland-client, libglvnd-egl,
# libglvnd-glx, ...).

FROM fedora:latest

RUN dnf install -y --setopt=install_weak_deps=False \
        gcc gcc-c++ clang pkgconf-pkg-config \
        mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
        fontconfig-devel freetype-devel expat-devel vulkan-loader-devel \
        mesa-libEGL-devel mesa-libGL-devel libglvnd-egl libglvnd-glx \
        librsvg2-tools patchelf \
        curl-minimal ca-certificates rpm-build tar gzip which \
    && dnf clean all

ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    CARGO_TARGET_DIR=/tmp/lumina-target \
    PATH=/usr/local/cargo/bin:$PATH

RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --no-modify-path --default-toolchain stable

RUN set -eux; \
    rust_version="$(rustc --version | awk '{print $2}')"; \
    major="${rust_version%%.*}"; \
    minor="${rust_version#*.}"; \
    minor="${minor%%.*}"; \
    if [ "$major" -lt 1 ] || { [ "$major" -eq 1 ] && [ "$minor" -lt 100 ]; }; then \
        echo "error: Rust >= 1.100 is required by Cargo.toml, found $rust_version" >&2; \
        exit 1; \
    fi; \
    rustc --version; \
    cargo --version

WORKDIR /src
