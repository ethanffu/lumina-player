#!/usr/bin/env bash
# Verify built Linux packages with cross-distribution containers.
#
# Usage: packaging/docker/verify-packages.sh [DIST_DIR]
#
# - .rpm    : Fedora container (rpm -qip / -qlp / -qpR)
# - .deb    : Ubuntu 24.04 container (dpkg-deb -I / -c)
# - .pacman : local tar (zstd) listing (bsdtar works without Arch)
# - .AppImage: local --version run and bundled-library audit (excludelist)
#
# Requires a running Docker daemon for the RPM/DEB metadata checks.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
DIST="${1:-$ROOT/dist}"
DIST="$(cd "$DIST" && pwd)"

fail=0

echo "==> Verifying .rpm metadata with fedora:latest"
RPM="$(ls "$DIST"/lumina-player-*.rpm 2>/dev/null | head -n1 || true)"
if [ -n "$RPM" ]; then
    docker run --rm -v "$DIST:/dist:ro" fedora:latest \
        sh -c 'rpm -qip /dist/lumina-player-*.rpm && rpm -qlp /dist/lumina-player-*.rpm && rpm -qpR /dist/lumina-player-*.rpm' \
        | sed -n '1,80p'
else
    echo "error: no .rpm found in $DIST" >&2
    fail=1
fi

echo
echo "==> Verifying .deb metadata with ubuntu:24.04"
DEB="$(ls "$DIST"/lumina-player_*.deb 2>/dev/null | head -n1 || true)"
if [ -n "$DEB" ]; then
    docker run --rm -v "$DIST:/dist:ro" ubuntu:24.04 \
        sh -c 'dpkg-deb -I /dist/lumina-player_*.deb && dpkg-deb -c /dist/lumina-player_*.deb && test "$(dpkg-deb -f /dist/lumina-player_*.deb Architecture)" = amd64' \
        | sed -n '1,80p'
else
    echo "error: no .deb found in $DIST" >&2
    fail=1
fi

echo
echo "==> Verifying .pacman (zstd tar) contents"
PACMAN="$(ls "$DIST"/lumina-player-*.pkg.tar.zst 2>/dev/null | head -n1 || true)"
if [ -n "$PACMAN" ]; then
    if command -v bsdtar >/dev/null 2>&1; then
        bsdtar -tf "$PACMAN"
    else
        tar --zstd -tf "$PACMAN"
    fi
else
    echo "error: no .pkg.tar.zst found in $DIST" >&2
    fail=1
fi

echo
echo "==> Verifying .AppImage version and excludelist"
APPIMAGE="$(ls "$DIST"/Lumina_Player-*.AppImage 2>/dev/null | head -n1 || true)"
if [ -n "$APPIMAGE" ]; then
    case "$(basename "$APPIMAGE")" in
        Lumina_Player-*-x86_64.AppImage) ;;
        *)
            echo "error: expected x86_64 AppImage artifact name, found: $(basename "$APPIMAGE")" >&2
            fail=1
            ;;
    esac
    "$APPIMAGE" --appimage-extract-and-run --version
    WORK="$(mktemp -d "${TMPDIR:-/tmp}/lumina-appimage-verify.XXXXXX")"
    trap 'rm -rf "$WORK"' EXIT
    (
        cd "$WORK"
        "$APPIMAGE" --appimage-extract >/dev/null
    )
    APP_ROOT="$WORK/squashfs-root"
    LIBS="$APP_ROOT/usr/lib/lumina-player"
    for required in \
        "$APP_ROOT/usr/share/applications/io.github.ethanffu.LuminaPlayer.desktop" \
        "$APP_ROOT/usr/share/metainfo/io.github.ethanffu.LuminaPlayer.metainfo.xml" \
        "$APP_ROOT/usr/share/doc/lumina-player/NOTICE"; do
        if [ ! -f "$required" ]; then
            echo "error: AppImage is missing ${required#"$APP_ROOT/"}" >&2
            fail=1
        fi
    done
    FORBIDDEN_REGEX='^(libc\.so|libm\.so|libGL\.so|libGLX.*\.so|libEGL.*\.so|libOpenGL\.so|libvulkan.*\.so|libva.*\.so|libdrm.*\.so|ld-linux.*\.so|libstdc\+\+\.so|libgcc_s\.so)'
    # Capture the complete listing first (including symlinks) so pipefail cannot
    # turn an early grep match into a false negative, and grep without -q so the
    # producer consumes the entire listing.
    if ! LIB_ENTRIES="$(find "$LIBS" -mindepth 1 -maxdepth 1 \
        \( -type f -o -type l \) -printf '%f\n')"; then
        echo "error: failed to audit bundled libraries in $LIBS" >&2
        fail=1
    else
        LIB_COUNT=0
        if [ -n "$LIB_ENTRIES" ]; then
            LIB_COUNT="$(printf '%s\n' "$LIB_ENTRIES" | wc -l)"
        fi
        echo "Bundled libraries: $LIB_COUNT"
        if FORBIDDEN_MATCHES="$(printf '%s\n' "$LIB_ENTRIES" | grep -E "$FORBIDDEN_REGEX")"; then
            echo "error: AppImage bundles forbidden host/driver libraries" >&2
            printf '%s\n' "$FORBIDDEN_MATCHES" >&2
            fail=1
        else
            echo "Excludelist check passed: no libc/libGL/libEGL/libvulkan/libva/libdrm/libstdc++/libgcc_s bundled"
        fi
    fi
else
    echo "error: no .AppImage found in $DIST" >&2
    fail=1
fi

exit "$fail"
