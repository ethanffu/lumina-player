# Fedora builder for Lumina Player (.rpm on the target distribution).
#
# Build the image:
#   docker build -f packaging/docker/fedora.Dockerfile -t lumina-builder:fedora .
# Build the RPM from a checkout:
#   docker run --rm -v "$PWD:/src" -w /src lumina-builder:fedora \
#       bash -lc 'cargo build --release --locked && cargo generate-rpm -p crates/lumina-app'
#
# Building on Fedora ensures the RPM's soname requirements match Fedora's
# package names (mpv-libs, vulkan-loader, libwayland-client, ...).

FROM fedora:latest

RUN dnf install -y --setopt=install_weak_deps=False \
        gcc gcc-c++ clang pkgconf-pkg-config \
        mpv-devel wayland-devel libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel \
        fontconfig-devel freetype-devel expat-devel vulkan-loader-devel \
        mesa-libEGL-devel mesa-libGL-devel librsvg2-tools patchelf \
        rust cargo rpm-build tar gzip which \
    && dnf clean all

ENV CARGO_TARGET_DIR=/tmp/lumina-target

WORKDIR /src
