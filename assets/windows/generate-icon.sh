#!/usr/bin/env bash
# Regenerate assets/windows/lumina-player.ico from the existing
# assets/icons/lumina-player.svg using tools that are already available in the
# Linux dev environment (rsvg-convert + ffmpeg). No downloads, no installs.
#
# The generated ICO contains multi-resolution 32-bit BGRA frames for
# 16/24/32/48/64/128/256 px. Visual rendering on a Windows desktop/taskbar/
# Explorer remains UNVERIFIED until checked on a real Windows 10/11 device.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
SVG="${LUMINA_ICON_SVG:-$ROOT/assets/icons/lumina-player.svg}"
OUT="${LUMINA_ICON_OUT:-$ROOT/assets/windows/lumina-player.ico}"
SIZES=(16 24 32 48 64 128 256)

for tool in rsvg-convert ffmpeg; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "error: missing required tool: $tool" >&2
        exit 1
    fi
done

if [ ! -f "$SVG" ]; then
    echo "error: source SVG not found: $SVG" >&2
    exit 1
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

inputs=()
maps=()
for i in "${!SIZES[@]}"; do
    size="${SIZES[$i]}"
    rsvg-convert -w "$size" -h "$size" "$SVG" -o "$tmp/icon-$size.png"
    inputs+=(-i "$tmp/icon-$size.png")
    maps+=(-map "$i:v")
done

ffmpeg -hide_banner -loglevel error -y \
    "${inputs[@]}" \
    "${maps[@]}" \
    -frames:v 1 \
    "$tmp/lumina-player.ico"

mkdir -p "$(dirname "$OUT")"
cp "$tmp/lumina-player.ico" "$OUT"
echo "wrote $OUT (${SIZES[*]} px frames)"
