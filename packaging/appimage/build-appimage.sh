#!/usr/bin/env bash
# Build a portable x86_64 AppImage for Lumina Player.
#
# Usage: packaging/appimage/build-appimage.sh [OUTPUT_DIR]
#
# The script:
#   1. creates an AppDir containing the release binary, desktop entry, icon,
#      AppStream metadata, licenses and AppRun;
#   2. resolves the binary's shared-library dependencies with `ldd` and
#      bundles its linked libmpv.so.2 SONAME plus non-core codec dependencies;
#   3. strictly refuses to bundle host-provided core/driver libraries
#      (glibc, libGL/libEGL, libvulkan, libva, libdrm, X11/Wayland, audio
#      servers, font stack) that must come from the host for GPU drivers,
#      hardware decoding and the active display server to work;
#   4. patches RPATHs with patchelf and packages the AppDir with appimagetool.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
OUT_DIR="${1:-$ROOT/dist}"
BIN="${LUMINA_BIN:-${CARGO_TARGET_DIR:+$CARGO_TARGET_DIR/release/lumina-player}}"
BIN="${BIN:-$ROOT/target/release/lumina-player}"
APPIMAGETOOL="${APPIMAGETOOL:-appimagetool}"
ARCH="${ARCH:-x86_64}"
HOST_ARCH="$(uname -m)"

if [ "$ARCH" != "x86_64" ] || [ "$HOST_ARCH" != "x86_64" ]; then
    echo "error: AppImage builds are x86_64-only (ARCH=$ARCH, host=$HOST_ARCH)" >&2
    exit 1
fi

VERSION="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n1)}"
if [ -z "$VERSION" ]; then
    echo "error: could not determine version from $ROOT/Cargo.toml" >&2
    exit 1
fi

for tool in patchelf ldd readelf rsvg-convert find install du awk; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: required tool '$tool' is not installed" >&2
        exit 1
    fi
done
if ! command -v "$APPIMAGETOOL" >/dev/null 2>&1; then
    echo "error: appimagetool not found (set APPIMAGETOOL=/path/to/appimagetool)" >&2
    exit 1
fi
if [ ! -x "$BIN" ]; then
    echo "error: release binary not found at $BIN (run: cargo build --release)" >&2
    exit 1
fi
BIN_MACHINE="$(readelf -h "$BIN" | sed -n 's/^[[:space:]]*Machine:[[:space:]]*//p')"
if [ "$BIN_MACHINE" != "Advanced Micro Devices X86-64" ]; then
    echo "error: $BIN is not an x86_64 ELF binary (Machine: ${BIN_MACHINE:-unknown}); AppImage builds are x86_64-only" >&2
    exit 1
fi

NEEDED_MPV="$(readelf -d "$BIN" | sed -n 's/.*Shared library: \[\(libmpv\.so\.[0-9]*\)\].*/\1/p' | head -n1)"
case "$NEEDED_MPV" in
    libmpv.so.2) ;;
    libmpv.so.1)
        echo "error: $BIN links unsupported $NEEDED_MPV; libmpv2 requires libmpv.so.2 (libmpv client API >= 2.2, Ubuntu 24.04+)" >&2
        exit 1
        ;;
    *)
        echo "error: expected libmpv.so.2 in $BIN (libmpv2 requires libmpv client API >= 2.2), found: ${NEEDED_MPV:-none}" >&2
        exit 1
        ;;
esac

mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/lumina-appimage.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

APPDIR="$WORK/AppDir"
LIBDIR="$APPDIR/usr/lib/lumina-player"
mkdir -p \
    "$APPDIR/usr/bin" \
    "$LIBDIR" \
    "$APPDIR/usr/share/applications" \
    "$APPDIR/usr/share/icons/hicolor/scalable/apps" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps" \
    "$APPDIR/usr/share/metainfo" \
    "$APPDIR/usr/share/doc/lumina-player"

# ---------------------------------------------------------------------------
# 1. Application files
# ---------------------------------------------------------------------------
install -Dm755 "$BIN" "$APPDIR/usr/bin/lumina-player"
install -Dm644 "$ROOT/assets/linux/io.github.ethanffu.LuminaPlayer.desktop" \
    "$APPDIR/usr/share/applications/io.github.ethanffu.LuminaPlayer.desktop"
install -Dm644 "$ROOT/assets/icons/lumina-player.svg" \
    "$APPDIR/usr/share/icons/hicolor/scalable/apps/lumina-player.svg"
install -Dm644 "$ROOT/assets/linux/io.github.ethanffu.LuminaPlayer.metainfo.xml" \
    "$APPDIR/usr/share/metainfo/io.github.ethanffu.LuminaPlayer.metainfo.xml"
install -Dm644 "$ROOT/LICENSE" "$APPDIR/usr/share/doc/lumina-player/LICENSE"
install -Dm644 "$ROOT/NOTICE" "$APPDIR/usr/share/doc/lumina-player/NOTICE"

BUILD_OS="Linux"
if [ -r /etc/os-release ]; then
    os_pretty_name="$(awk -F= '$1 == "PRETTY_NAME" { gsub(/"/, "", $2); print $2; exit }' /etc/os-release)"
    if [ -n "$os_pretty_name" ]; then
        BUILD_OS="$os_pretty_name"
    fi
fi

cat > "$APPDIR/usr/share/doc/lumina-player/THIRD-PARTY.md" <<EOF
# Third-party components

Lumina Player is licensed under the Apache License 2.0 (see LICENSE).

This AppImage bundles \`${NEEDED_MPV}\` and its non-core codec shared
libraries, which are built from ${BUILD_OS} official packages and are free
software under their respective LGPL / GPL licenses (mpv / libmpv under
LGPL-2.1-or-later, FFmpeg codec libraries under LGPL/GPL, libass, libplacebo
and related projects). The AppImage keeps libmpv as a separate dynamically
linked shared library in \`usr/lib/lumina-player\` so it can be replaced by the
user.

Corresponding source code can be obtained from the distribution package
archive of ${BUILD_OS} (for example with \`apt-get source <package>\` after
enabling deb-src entries in \`/etc/apt/sources.list.d/ubuntu.sources\` on
Debian/Ubuntu) for packages such as \`mpv\`, \`ffmpeg\`, \`libass9\`,
\`libplacebo\` and their dependencies, or directly from the respective upstream
projects: https://mpv.io, https://ffmpeg.org, https://github.com/libass/libass,
and https://code.videolan.org/videolan/libplacebo.

Host-provided libraries (glibc, libGL, libEGL, libvulkan, libva, libdrm,
Wayland/X11, PipeWire/PulseAudio, fontconfig) are intentionally NOT bundled
and must be provided by the host with working GPU or software drivers. On
Ubuntu 24.04+ the libEGL.so.1 and libGL.so.1 runtime libraries are provided
by the libegl1 and libgl1 packages (plus the Mesa libraries/drivers they
depend on); on current Fedora they are provided by libglvnd-egl and
libglvnd-glx (pulling mesa-libEGL, mesa-libGL and mesa-dri-drivers). This
AppImage is x86_64-only.
EOF

# AppDir root metadata required by appimagetool (.DirIcon must be PNG).
cp "$ROOT/assets/linux/io.github.ethanffu.LuminaPlayer.desktop" \
    "$APPDIR/io.github.ethanffu.LuminaPlayer.desktop"
rsvg-convert -w 256 -h 256 "$ROOT/assets/icons/lumina-player.svg" -o "$APPDIR/lumina-player.png"
install -Dm644 "$APPDIR/lumina-player.png" \
    "$APPDIR/usr/share/icons/hicolor/256x256/apps/lumina-player.png"
ln -sf lumina-player.png "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
# AppRun for Lumina Player: rely on the $ORIGIN-patched RPATH embedded in the
# executable and bundled libraries so libmpv resolves without overriding the
# host's GPU, display-server and audio library lookup.
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/lumina-player" "$@"
EOF
chmod 755 "$APPDIR/AppRun"

# ---------------------------------------------------------------------------
# 2. Bundle linked libmpv SONAME + non-core dependencies
# ---------------------------------------------------------------------------
# Never bundle host-provided / driver / system libraries. This strict list
# covers the AppImage excludelist plus everything that must match the host
# GPU stack, display server and audio server.
EXCLUDE_REGEX='^(ld-linux.*\.so|libc\.so|libm\.so|libpthread.*\.so|libdl\.so|librt\.so|libresolv\.so|libutil\.so|libnsl\.so|libanl\.so|libnss_.*\.so|libstdc\+\+\.so|libgcc_s\.so|libGL\.so|libGLX.*\.so|libGLdispatch\.so|libOpenGL\.so|libGLU\.so|libGLES.*\.so|libEGL.*\.so|libvulkan.*\.so|libva.*\.so|libdrm.*\.so|libgbm\.so|libglapi\.so|libnvidia.*\.so|libcuda.*\.so|libvdpau.*\.so|libX11.*\.so|libXext\.so|libXfixes\.so|libXrandr\.so|libXrender\.so|libXi\.so|libXcursor\.so|libXinerama\.so|libXau\.so|libXdmcp\.so|libXxf86vm\.so|libxcb.*\.so|libxkbcommon.*\.so|libwayland-.*\.so|libSM\.so|libICE\.so|libasound\.so|libpulse.*\.so|libpipewire.*\.so|libjack.*\.so|libdbus-1\.so|libsystemd\.so|libudev\.so|libfontconfig\.so|libfreetype\.so|libexpat\.so)'

# Critical libraries that must never appear inside the AppDir.
CRITICAL_REGEX='^(libc\.so|libm\.so|libGL\.so|libGLX.*\.so|libEGL.*\.so|libOpenGL\.so|libvulkan.*\.so|libva.*\.so|libdrm.*\.so|ld-linux.*\.so|libstdc\+\+\.so|libgcc_s\.so)'

# Collect `ldd` output for the binary (already transitive) + libmpv trees.
declare -A VISITED=()
queue=("$APPDIR/usr/bin/lumina-player")
bundled_count=0
skipped_count=0

while [ "${#queue[@]}" -gt 0 ]; do
    current="${queue[0]}"
    queue=("${queue[@]:1}")
    if ! ldd_output="$(ldd "$current" 2>&1)"; then
        echo "error: ldd failed while resolving dependencies of $current:" >&2
        printf '%s\n' "$ldd_output" >&2
        exit 1
    fi
    missing_libs="$(printf '%s\n' "$ldd_output" | grep 'not found' || true)"
    if [ -n "$missing_libs" ]; then
        echo "error: unresolved shared library dependency while bundling $current:" >&2
        printf '%s\n' "$missing_libs" >&2
        exit 1
    fi
    libs="$(printf '%s\n' "$ldd_output" | awk '{ for (i = 1; i <= NF; i++) if ($i ~ /^\//) { print $i; break } }')"
    while IFS= read -r lib; do
        [ -n "$lib" ] || continue
        [ -f "$lib" ] || continue
        name="$(basename "$lib")"
        if [ -n "${VISITED[$name]:-}" ]; then
            continue
        fi
        VISITED[$name]=1
        if [[ "$name" =~ $EXCLUDE_REGEX ]]; then
            skipped_count=$((skipped_count + 1))
            continue
        fi
        src="$(readlink -f "$lib")"
        cp -L "$src" "$LIBDIR/$name"
        chmod 644 "$LIBDIR/$name"
        bundled_count=$((bundled_count + 1))
        queue+=("$LIBDIR/$name")
    done <<< "$libs"
done

if [ ! -f "$LIBDIR/$NEEDED_MPV" ]; then
    echo "error: $NEEDED_MPV was not bundled; check the ldd output of $BIN" >&2
    exit 1
fi

# Hard safety check: no critical system/driver library may be bundled.
# Capture the complete listing first (including symlinks) so pipefail cannot
# turn an early grep match into a false negative, and grep without -q so the
# producer consumes the entire listing.
if ! library_entries="$(find "$LIBDIR" -mindepth 1 -maxdepth 1 \
    \( -type f -o -type l \) -printf '%f\n')"; then
    echo "error: failed to audit bundled libraries in $LIBDIR" >&2
    exit 1
fi
if critical_matches="$(printf '%s\n' "$library_entries" | grep -E "$CRITICAL_REGEX")"; then
    echo "error: excludelist violation - a critical host library was bundled:" >&2
    printf '%s\n' "$critical_matches" >&2
    exit 1
fi

# ---------------------------------------------------------------------------
# 3. RPATH fixes (patchelf)
# ---------------------------------------------------------------------------
patchelf --set-rpath '$ORIGIN/../lib/lumina-player' "$APPDIR/usr/bin/lumina-player"
while IFS= read -r -d '' lib; do
    patchelf --set-rpath '$ORIGIN' "$lib"
done < <(find "$LIBDIR" -maxdepth 1 -type f -name '*.so*' -print0)

# ---------------------------------------------------------------------------
# 4. Package with appimagetool
# ---------------------------------------------------------------------------
OUTPUT="$OUT_DIR/Lumina_Player-${VERSION}-${ARCH}.AppImage"
rm -f "$OUTPUT"
ARCH="$ARCH" "$APPIMAGETOOL" -n --no-check-permissions "$APPDIR" "$OUTPUT"
chmod 755 "$OUTPUT"

echo "AppImage created: $OUTPUT"
echo "  bundled libraries: $bundled_count (skipped host/driver libraries: $skipped_count)"
du -h "$OUTPUT" | awk '{print "  size: " $1}'
