#!/usr/bin/env bash
# Build an unsigned, compressed UDZO DMG from a Lumina Player.app bundle.
#
# UNVERIFIED: this script requires macOS because it uses Apple's hdiutil and
# ditto. DMG creation and mounting have not been verified on a real Mac or
# macOS runner yet. It does NOT sign or notarize the app or DMG; see
# sign-and-notarize.sh and docs/MACOS.md.
#
# Usage: packaging/macos/build-dmg.sh [OPTIONS]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

usage() {
    cat <<'EOF'
Usage: packaging/macos/build-dmg.sh [OPTIONS]

Create an unsigned compressed (UDZO) DMG containing "Lumina Player.app"
and an /Applications symlink.

Options:
  --app PATH       Path to "Lumina Player.app" (default: <repo>/dist/Lumina Player.app)
  --out PATH       Output DMG path (default: <repo>/dist/Lumina_Player-<version>.dmg)
  --volname NAME   Mounted volume name (default: "Lumina Player")
  -h, --help       Show this help and exit

Requires: macOS (hdiutil, ditto). No signing, notarization or network access.
EOF
}

die() {
    echo "error: $*" >&2
    exit 1
}

APP="$ROOT/dist/Lumina Player.app"
OUT=""
VOLNAME="Lumina Player"

while [ "$#" -gt 0 ]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --app)
            [ "$#" -ge 2 ] || die "--app requires a path"
            APP="$2"
            shift 2
            ;;
        --out)
            [ "$#" -ge 2 ] || die "--out requires a path"
            OUT="$2"
            shift 2
            ;;
        --volname)
            [ "$#" -ge 2 ] || die "--volname requires a name"
            VOLNAME="$2"
            shift 2
            ;;
        *)
            die "unknown argument: $1 (use --help for usage)"
            ;;
    esac
done

if [ "$(uname -s)" != "Darwin" ]; then
    die "build-dmg.sh requires macOS (hdiutil); current OS is $(uname -s). Build the DMG on a Mac or macOS runner."
fi
command -v hdiutil >/dev/null 2>&1 || die "hdiutil is not available"
command -v ditto >/dev/null 2>&1 || die "ditto is not available"

[ -d "$APP" ] || die "app bundle not found: $APP (run packaging/macos/build-app.sh first)"
[ -f "$APP/Contents/Info.plist" ] || die "not an app bundle (missing Info.plist): $APP"

if [ -z "$OUT" ]; then
    VERSION="$(awk -F'"' '
        /^\[workspace\.package\]/ { in_pkg = 1; next }
        /^\[/ { in_pkg = 0 }
        in_pkg && /^version[[:space:]]*=/ { print $2; exit }
    ' "$ROOT/Cargo.toml")"
    [ -n "$VERSION" ] || VERSION="0.0.0"
    OUT="$ROOT/dist/Lumina_Player-${VERSION}.dmg"
fi

OUT_DIR="$(dirname "$OUT")"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
OUT="$OUT_DIR/$(basename "$OUT")"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/lumina-dmg.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

STAGE="$WORK/dmg"
mkdir -p "$STAGE"
ditto "$APP" "$STAGE/Lumina Player.app"
ln -s /Applications "$STAGE/Applications"

rm -f "$OUT"
hdiutil create \
    -volname "$VOLNAME" \
    -srcfolder "$STAGE" \
    -ov \
    -format UDZO \
    "$OUT"
hdiutil verify "$OUT"

echo "built unsigned DMG: $OUT"
echo "note: sign and notarize both the app and DMG before distribution (packaging/macos/sign-and-notarize.sh)" >&2
