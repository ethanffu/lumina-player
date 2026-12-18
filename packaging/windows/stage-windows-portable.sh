#!/usr/bin/env bash
# DRAFT / UNVERIFIED ON WINDOWS.
#
# Stage a portable Windows zip for Lumina Player. This script does not build
# the binary, download runtime files, sign anything, or upload artifacts; it
# only copies already-provisioned inputs into a local staging directory and
# zips it.
#
# Required input (environment):
#   LUMINA_MPV_DLL   path to the Windows x64 `libmpv-2.dll` runtime (no download)
#
# Optional inputs:
#   LUMINA_BIN       path to the built Windows `lumina-player.exe`
#                    (default: <repo>/target/release/lumina-player.exe)
#   LUMINA_LICENSE   default: <repo>/LICENSE
#   LUMINA_NOTICE    default: <repo>/NOTICE
#   DIST_DIR         default: <repo>/dist/windows
#   VERSION          default: parsed from [workspace.package] in Cargo.toml
#
# Outputs:
#   $DIST_DIR/stage/Lumina Player/{lumina-player.exe,libmpv-2.dll,LICENSE,NOTICE}
#   $DIST_DIR/Lumina_Player-<version>-win64-unsigned-portable.zip
#
# Requirements: bash and zip (or the 7-Zip CLI as a fallback), plus the
# already-provisioned inputs above.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

if [ "${1:-}" = "--help" ] || [ "${1:-}" = "-h" ]; then
    sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
fi
if [ "$#" -ne 0 ]; then
    echo "error: unexpected arguments; configure inputs with environment variables (see --help)" >&2
    exit 2
fi

BIN="${LUMINA_BIN:-$ROOT/target/release/lumina-player.exe}"
MPV_DLL="${LUMINA_MPV_DLL:-}"
LICENSE="${LUMINA_LICENSE:-$ROOT/LICENSE}"
NOTICE="${LUMINA_NOTICE:-$ROOT/NOTICE}"
DIST_DIR="${DIST_DIR:-$ROOT/dist/windows}"

if [ -z "$MPV_DLL" ]; then
    echo "error: LUMINA_MPV_DLL is required (path to libmpv-2.dll); this script never downloads it" >&2
    exit 1
fi

ZIP_TOOL=""
if command -v zip >/dev/null 2>&1; then
    ZIP_TOOL="zip"
elif command -v 7z >/dev/null 2>&1; then
    ZIP_TOOL="7z"
elif command -v 7za >/dev/null 2>&1; then
    ZIP_TOOL="7za"
elif [ -x "/c/Program Files/7-Zip/7z.exe" ]; then
    ZIP_TOOL="/c/Program Files/7-Zip/7z.exe"
fi
if [ -z "$ZIP_TOOL" ]; then
    echo "error: missing required tool: zip (or 7z/7za fallback)" >&2
    exit 1
fi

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

require_pe() {
    local path="$1"
    local label="$2"
    if [ ! -s "$path" ]; then
        echo "error: $label not found or empty: $path" >&2
        exit 1
    fi
    local magic
    magic="$(head -c 2 "$path")"
    if [ "$magic" != "MZ" ]; then
        echo "error: $label is not a Windows PE/MZ file: $path" >&2
        exit 1
    fi
}

require_file() {
    local path="$1"
    local label="$2"
    if [ ! -s "$path" ]; then
        echo "error: $label not found or empty: $path" >&2
        exit 1
    fi
}

require_pe "$BIN" "Windows binary (LUMINA_BIN)"
require_pe "$MPV_DLL" "libmpv runtime (LUMINA_MPV_DLL)"
dll_name="$(basename -- "$MPV_DLL")"
if [ "${dll_name,,}" != "libmpv-2.dll" ]; then
    echo "error: LUMINA_MPV_DLL must be libmpv-2.dll (got $dll_name)" >&2
    exit 1
fi
require_file "$LICENSE" "license file"
require_file "$NOTICE" "NOTICE file"

case "$DIST_DIR" in
    /*) ;;
    *) DIST_DIR="$PWD/$DIST_DIR" ;;
esac
if [ "$DIST_DIR" = "/" ]; then
    echo "error: refusing to use / as DIST_DIR" >&2
    exit 1
fi

STAGE_PARENT="$DIST_DIR/stage"
STAGE_DIR="$STAGE_PARENT/Lumina Player"
ZIP_NAME="Lumina_Player-${VERSION}-win64-unsigned-portable.zip"
ZIP_PATH="$DIST_DIR/$ZIP_NAME"

rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR"

cp "$BIN" "$STAGE_DIR/lumina-player.exe"
cp "$MPV_DLL" "$STAGE_DIR/libmpv-2.dll"
cp "$LICENSE" "$STAGE_DIR/LICENSE"
cp "$NOTICE" "$STAGE_DIR/NOTICE"

rm -f "$ZIP_PATH"
(
    cd "$STAGE_PARENT"
    if [ "$ZIP_TOOL" = "zip" ]; then
        zip -qr -X "$ZIP_PATH" "Lumina Player"
    else
        "$ZIP_TOOL" a -tzip -bd -y "$ZIP_PATH" "Lumina Player" >/dev/null
    fi
)

echo "staged $STAGE_DIR"
echo "wrote $ZIP_PATH"
if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$ZIP_PATH"
fi
