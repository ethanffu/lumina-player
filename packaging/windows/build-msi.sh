#!/usr/bin/env bash
# UNVERIFIED ON WINDOWS (unsigned MSI skeleton).
#
# Build the unsigned per-user WiX MSI for Lumina Player (Windows x64) from the
# staged payload produced by `stage-windows-portable.sh`. This script does not
# download, sign, or upload anything.
#
# Optional inputs (environment):
#   VERSION      default: parsed from [workspace.package] in Cargo.toml
#   STAGE_DIR    default: <repo>/dist/windows/stage/Lumina Player
#   OUT_DIR      default: <repo>/dist/windows
#   OUT_FILE     default: <OUT_DIR>/Lumina_Player-<version>-win64-unsigned.msi
#   ICON_FILE    default: <repo>/assets/windows/lumina-player.ico
#   WIX_BIN      default: `wix` / `wix.exe` on PATH (WiX v4/v5 CLI)
#
# Requirements:
#   - WiX Toolset v5 CLI (`wix build`), e.g. on Windows:
#       dotnet tool install --global wix --version 5.0.2
#   - The staged payload directory from `stage-windows-portable.sh`
#   - bash (Git Bash on Windows)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

if [ "${1:-}" = "--help" ] || [ "${1:-}" = "-h" ]; then
    sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
fi
if [ "$#" -ne 0 ]; then
    echo "error: unexpected arguments; configure inputs with environment variables (see --help)" >&2
    exit 2
fi

STAGE_DIR="${STAGE_DIR:-$ROOT/dist/windows/stage/Lumina Player}"
OUT_DIR="${OUT_DIR:-$ROOT/dist/windows}"
ICON_FILE="${ICON_FILE:-$ROOT/assets/windows/lumina-player.ico}"
WXS_FILE="$SCRIPT_DIR/lumina-player.wxs"

if [ -z "${VERSION:-}" ]; then
    VERSION="$(awk '
        /^\[workspace\.package\]/ { in_pkg = 1; next }
        /^\[/ { in_pkg = 0 }
        in_pkg && /^version[[:space:]]*=/ {
            match($0, /"[^"]+"/)
            print substr($0, RSTART + 1, RLENGTH - 2)
            exit
        }
    ' "$ROOT/Cargo.toml")"
fi
if [ -z "$VERSION" ]; then
    echo "error: could not determine version from Cargo.toml; set VERSION explicitly" >&2
    exit 1
fi
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "error: Windows packaging requires a MAJOR.MINOR.PATCH version, got: $VERSION" >&2
    exit 1
fi

WIX="${WIX_BIN:-}"
if [ -z "$WIX" ]; then
    if command -v wix >/dev/null 2>&1; then
        WIX="$(command -v wix)"
    elif command -v wix.exe >/dev/null 2>&1; then
        WIX="$(command -v wix.exe)"
    else
        echo "error: WiX CLI not found; install WiX v5 (dotnet tool install --global wix --version 5.0.2) or set WIX_BIN" >&2
        exit 1
    fi
fi

if [ ! -f "$WXS_FILE" ]; then
    echo "error: WiX source not found: $WXS_FILE" >&2
    exit 1
fi
if [ ! -s "$ICON_FILE" ]; then
    echo "error: icon file not found or empty: $ICON_FILE" >&2
    exit 1
fi
for required in lumina-player.exe libmpv-2.dll LICENSE NOTICE; do
    if [ ! -s "$STAGE_DIR/$required" ]; then
        echo "error: staged payload missing $required: $STAGE_DIR/$required" >&2
        exit 1
    fi
done

OUT_FILE="${OUT_FILE:-$OUT_DIR/Lumina_Player-${VERSION}-win64-unsigned.msi}"
case "$OUT_DIR" in
    /*) ;;
    *) OUT_DIR="$PWD/$OUT_DIR" ;;
esac
case "$OUT_FILE" in
    /*) ;;
    *) OUT_FILE="$PWD/$OUT_FILE" ;;
esac
case "$STAGE_DIR" in
    /*) ;;
    *) STAGE_DIR="$PWD/$STAGE_DIR" ;;
esac
case "$ICON_FILE" in
    /*) ;;
    *) ICON_FILE="$PWD/$ICON_FILE" ;;
esac

mkdir -p "$(dirname "$OUT_FILE")"
rm -f "$OUT_FILE"

# WiX runs natively on Windows, so hand it Windows-style paths when running
# under Git Bash/MSYS (where `cygpath` is available).
to_wix_path() {
    local path="$1"
    if command -v cygpath >/dev/null 2>&1; then
        cygpath -w "$path"
    else
        printf '%s' "$path"
    fi
}

cd "$ROOT"
echo "building unsigned MSI with $WIX"
"$WIX" build packaging/windows/lumina-player.wxs \
    -arch x64 \
    -d "AppVersion=$VERSION" \
    -d "StageDir=$(to_wix_path "$STAGE_DIR")" \
    -d "IconPath=$(to_wix_path "$ICON_FILE")" \
    -o "$(to_wix_path "$OUT_FILE")"

if [ ! -s "$OUT_FILE" ]; then
    echo "error: MSI output not produced: $OUT_FILE" >&2
    exit 1
fi

echo "wrote $OUT_FILE"
if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$OUT_FILE"
fi
