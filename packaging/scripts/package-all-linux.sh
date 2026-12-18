#!/usr/bin/env bash
# Build all four Linux packages for Lumina Player into dist/:
#   .deb      (cargo-deb)
#   .rpm      (cargo-generate-rpm)
#   .pacman   (makepkg -> .pkg.tar.zst)
#   .AppImage (patchelf + appimagetool)
# and write dist/SHA256SUMS.
#
# Requirements: Rust >= 1.100, cargo, cargo-deb, cargo-generate-rpm, makepkg,
# patchelf, appimagetool, rsvg-convert, binutils/ldd, dpkg-deb. This local
# all-formats orchestrator is intended for x86_64 Arch Linux hosts (the
# PKGBUILD is x86_64-only and the AppImage is x86_64-only). On Arch with a
# rustup toolchain, makepkg is invoked with --nodeps because rustup's
# cargo/rust are not registered in the pacman database; the PKGBUILD still
# declares all runtime/build dependencies.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
DIST="$ROOT/dist"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)"
ARCH="x86_64"

if [ "$(uname -m)" != "$ARCH" ]; then
    echo "error: package-all-linux.sh only supports $ARCH hosts (found $(uname -m))" >&2
    exit 1
fi

missing=()
for tool in cargo makepkg patchelf appimagetool rsvg-convert sha256sum readelf dpkg-deb; do
    command -v "$tool" >/dev/null 2>&1 || missing+=("$tool")
done
if [ "${#missing[@]}" -gt 0 ]; then
    echo "error: missing required tools: ${missing[*]}" >&2
    exit 1
fi
if ! cargo deb --version >/dev/null 2>&1; then
    echo "error: cargo-deb is not installed (cargo install cargo-deb)" >&2
    exit 1
fi
if ! cargo generate-rpm --version >/dev/null 2>&1; then
    echo "error: cargo-generate-rpm is not installed (cargo install cargo-generate-rpm)" >&2
    exit 1
fi

echo "==> Lumina Player $VERSION — packaging all Linux formats into $DIST"
mkdir -p "$DIST"
rm -f "$DIST"/lumina-player-*.deb "$DIST"/lumina-player_*.deb "$DIST"/lumina-player-*.rpm \
      "$DIST"/lumina-player-*.pkg.tar.zst "$DIST"/Lumina_Player-*.AppImage \
      "$DIST/SHA256SUMS"

# ---------------------------------------------------------------------------
# Release binary (shared by .deb, .rpm, .pacman and .AppImage)
# ---------------------------------------------------------------------------
echo "==> [1/5] Building release binary"
cd "$ROOT"
cargo build --release --locked --bin lumina-player

# ---------------------------------------------------------------------------
# .deb (cargo-deb, reuses the freshly built binary)
# ---------------------------------------------------------------------------
echo "==> [2/5] Building .deb"
rm -f "$TARGET_DIR"/debian/lumina-player_*.deb
deb_args=()
if [[ -f /etc/arch-release ]]; then
    deb_args+=(--variant arch)
fi
mpv_soname="$(readelf -d "$TARGET_DIR/release/lumina-player" | sed -n 's/.*Shared library: \[\(libmpv\.so\.[0-9]*\)\].*/\1/p' | head -n1)"
case "$mpv_soname" in
    libmpv.so.2) mpv_package=libmpv2 ;;
    libmpv.so.1)
        echo "error: unsupported libmpv SONAME $mpv_soname; libmpv2 requires libmpv.so.2 (libmpv client API >= 2.2, Ubuntu 24.04+)" >&2
        exit 1
        ;;
    *)
        echo "error: expected libmpv.so.2 (libmpv2 requires libmpv client API >= 2.2), found: ${mpv_soname:-none}" >&2
        exit 1
        ;;
esac
cargo deb -p lumina-app --no-build --quiet "${deb_args[@]}" -o "$DIST"
deb_files=("$DIST"/lumina-player_*.deb)
if [ "${#deb_files[@]}" -ne 1 ] || [ ! -f "${deb_files[0]}" ]; then
    echo "error: expected exactly one .deb in $DIST" >&2
    exit 1
fi
depends="$(dpkg-deb -f "${deb_files[0]}" Depends)"
if ! printf '%s\n' "$depends" | grep -Eq "(^|, *)$mpv_package( |,|$)"; then
    echo "error: .deb dependencies do not match $mpv_soname: $depends" >&2
    exit 1
fi
deb_arch="$(dpkg-deb -f "${deb_files[0]}" Architecture)"
if [ "$deb_arch" != "amd64" ]; then
    echo "error: expected amd64 .deb, found architecture: $deb_arch" >&2
    exit 1
fi

# ---------------------------------------------------------------------------
# .rpm (cargo-generate-rpm)
# ---------------------------------------------------------------------------
echo "==> [3/5] Building .rpm"
cargo generate-rpm -p crates/lumina-app -o "$DIST" >/dev/null

# ---------------------------------------------------------------------------
# .pacman / .pkg.tar.zst (makepkg; shares CARGO_TARGET_DIR with the workspace)
# ---------------------------------------------------------------------------
echo "==> [4/5] Building .pacman package with makepkg"
(
    cd "$ROOT/packaging/arch"
    PKGDEST="$DIST" \
    CARGO_TARGET_DIR="$TARGET_DIR" \
    LUMINA_REPO_ROOT="$ROOT" \
    PKGEXT='.pkg.tar.zst' \
        makepkg --nodeps --noconfirm --force
)
rm -rf "$ROOT/packaging/arch/pkg" "$ROOT/packaging/arch/src"

# ---------------------------------------------------------------------------
# .AppImage
# ---------------------------------------------------------------------------
echo "==> [5/5] Building .AppImage"
LUMINA_BIN="$TARGET_DIR/release/lumina-player" ARCH="$ARCH" \
    "$ROOT/packaging/appimage/build-appimage.sh" "$DIST"

# ---------------------------------------------------------------------------
# Checksums
# ---------------------------------------------------------------------------
echo "==> Generating SHA256SUMS"
(
    cd "$DIST"
    sha256sum lumina-player-* lumina-player_* Lumina_Player-* > SHA256SUMS
)

echo
echo "==> Packages built in $DIST"
ls -lh "$DIST"
echo
cat "$DIST/SHA256SUMS"
