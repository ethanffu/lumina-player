#!/usr/bin/env bash
# Assemble an unsigned Lumina Player.app bundle from a built executable.
#
# This draft is intentionally runnable on Linux so bundle layout assembly can
# be validated in CI; it does NOT codesign, notarize, or verify launchability
# on macOS. See packaging/macos/README.md and docs/MACOS.md.
#
# Usage: packaging/macos/build-app.sh [OPTIONS]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TEMPLATE="$SCRIPT_DIR/Info.plist"

usage() {
    cat <<'EOF'
Usage: packaging/macos/build-app.sh [OPTIONS]

Assemble an unsigned "Lumina Player.app" bundle layout.

Options:
  --bin PATH           Built lumina-player executable to place in Contents/MacOS/
                       (default: $LUMINA_BIN, then
                       target/universal-apple-darwin/release/lumina-player,
                       $CARGO_TARGET_DIR/release/lumina-player, or
                       target/release/lumina-player)
  --out DIR            Output directory for "Lumina Player.app"
                       (default: <repo>/dist)
  --version STR        CFBundleShortVersionString value
                       (default: workspace version from Cargo.toml)
  --build-number STR   CFBundleVersion value, numeric dots only
                       (default: $LUMINA_BUILD_NUMBER or "1")
  --min-macos STR      LSMinimumSystemVersion value
                       (default: $LUMINA_MIN_MACOS or "13.0")
  --icon PATH          Path to an .icns file to copy as LuminaPlayer.icns
                       (default: assets/macos/LuminaPlayer.icns if present;
                       missing default icon warns and skips)
  --frameworks-dir DIR Copy top-level *.dylib files from DIR into
                       Contents/Frameworks/ unchanged. No install_name_tool or
                       rpath rewriting is performed; that is macOS-only and
                       not verified here.
  -h, --help           Show this help and exit

Placeholders in Info.plist (substituted via python3 + plistlib):
  @@VERSION@@, @@BUILD_NUMBER@@, @@MIN_MACOS@@

Requires: bash, python3, install. No signing, notarization or network access.
EOF
}

die() {
    echo "error: $*" >&2
    exit 1
}

BIN="${LUMINA_BIN:-}"
OUT_DIR="$ROOT/dist"
VERSION=""
BUILD_NUMBER="${LUMINA_BUILD_NUMBER:-1}"
MIN_MACOS="${LUMINA_MIN_MACOS:-13.0}"
ICON=""
ICON_EXPLICIT=0
FRAMEWORKS_DIR=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --bin)
            [ "$#" -ge 2 ] || die "--bin requires a path"
            BIN="$2"
            shift 2
            ;;
        --out|--output)
            [ "$#" -ge 2 ] || die "$1 requires a directory"
            OUT_DIR="$2"
            shift 2
            ;;
        --version)
            [ "$#" -ge 2 ] || die "--version requires a value"
            VERSION="$2"
            shift 2
            ;;
        --build-number)
            [ "$#" -ge 2 ] || die "--build-number requires a value"
            BUILD_NUMBER="$2"
            shift 2
            ;;
        --min-macos)
            [ "$#" -ge 2 ] || die "--min-macos requires a value"
            MIN_MACOS="$2"
            shift 2
            ;;
        --icon)
            [ "$#" -ge 2 ] || die "--icon requires a path"
            ICON="$2"
            ICON_EXPLICIT=1
            shift 2
            ;;
        --frameworks-dir)
            [ "$#" -ge 2 ] || die "--frameworks-dir requires a directory"
            FRAMEWORKS_DIR="$2"
            shift 2
            ;;
        --)
            shift
            break
            ;;
        -*)
            echo "error: unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
        *)
            die "unexpected argument: $1 (use --help for usage)"
            ;;
    esac
done
[ "$#" -eq 0 ] || die "unexpected argument: $1 (use --help for usage)"

if [ -z "$BIN" ]; then
    for candidate in \
        "$ROOT/target/universal-apple-darwin/release/lumina-player" \
        "${CARGO_TARGET_DIR:+$CARGO_TARGET_DIR/release/lumina-player}" \
        "$ROOT/target/release/lumina-player"; do
        if [ -n "$candidate" ] && [ -f "$candidate" ]; then
            BIN="$candidate"
            break
        fi
    done
fi
[ -n "$BIN" ] || die "no built binary found; pass --bin PATH or set LUMINA_BIN (run cargo build --release first)"
[ -f "$BIN" ] || die "binary not found: $BIN"
[ -x "$BIN" ] || die "binary is not executable: $BIN"

if [ -z "$VERSION" ]; then
    VERSION="$(awk -F'"' '
        /^\[workspace\.package\]/ { in_pkg = 1; next }
        /^\[/ { in_pkg = 0 }
        in_pkg && /^version[[:space:]]*=/ { print $2; exit }
    ' "$ROOT/Cargo.toml")"
fi
[ -n "$VERSION" ] || die "could not determine version from Cargo.toml; pass --version"
case "$VERSION" in
    *[!0-9A-Za-z._-]*) die "invalid version '$VERSION'; use letters, digits, '.', '_' or '-'" ;;
esac
case "$BUILD_NUMBER" in
    ""|*[!0-9.]*|.*|*..*|*.) die "invalid --build-number '$BUILD_NUMBER'; use numeric dot-separated integers" ;;
esac
case "$MIN_MACOS" in
    ""|*[!0-9.]*|.*|*..*|*.) die "invalid --min-macos '$MIN_MACOS'; use a version such as 13.0" ;;
esac
case "$VERSION$BUILD_NUMBER$MIN_MACOS" in
    *@@*) die "substituted plist values must not contain @@ placeholder tokens" ;;
esac

[ -f "$TEMPLATE" ] || die "Info.plist template not found: $TEMPLATE"
command -v python3 >/dev/null 2>&1 || die "python3 is required to substitute Info.plist tokens"

if [ "$ICON_EXPLICIT" -eq 1 ]; then
    [ -f "$ICON" ] || die "icon not found: $ICON"
else
    ICON="$ROOT/assets/macos/LuminaPlayer.icns"
fi

if [ -n "$FRAMEWORKS_DIR" ]; then
    [ -d "$FRAMEWORKS_DIR" ] || die "frameworks directory not found: $FRAMEWORKS_DIR"
fi

mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
APP_DIR="$OUT_DIR/Lumina Player.app"
CONTENTS="$APP_DIR/Contents"
RESOURCES="$CONTENTS/Resources"

rm -rf "$APP_DIR"
mkdir -p "$CONTENTS/MacOS" "$RESOURCES"

install -m 755 "$BIN" "$CONTENTS/MacOS/lumina-player"

python3 - "$TEMPLATE" "$CONTENTS/Info.plist" "$VERSION" "$BUILD_NUMBER" "$MIN_MACOS" <<'PY'
import plistlib
import re
import sys

template_path, output_path, version, build_number, min_macos = sys.argv[1:6]
with open(template_path, "rb") as handle:
    info = plistlib.load(handle)

if not isinstance(info, dict):
    raise SystemExit("error: Info.plist template root must be a dictionary")

replacements = {
    "@@VERSION@@": version,
    "@@BUILD_NUMBER@@": build_number,
    "@@MIN_MACOS@@": min_macos,
}


def substitute(value):
    if isinstance(value, str):
        for token, replacement in replacements.items():
            value = value.replace(token, replacement)
        return value
    if isinstance(value, list):
        return [substitute(item) for item in value]
    if isinstance(value, dict):
        return {key: substitute(item) for key, item in value.items()}
    return value


info = substitute(info)
serialized = plistlib.dumps(info, fmt=plistlib.FMT_XML, sort_keys=False).decode("utf-8")
leftover = sorted(set(re.findall(r"@@[A-Z0-9_]+@@", serialized)))
if leftover:
    raise SystemExit(f"error: unsubstituted Info.plist tokens: {', '.join(leftover)}")

expected_identifier = "io.github.ethanffu.LuminaPlayer"
if info.get("CFBundleIdentifier") != expected_identifier:
    raise SystemExit(
        f"error: unexpected CFBundleIdentifier {info.get('CFBundleIdentifier')!r}; "
        f"expected {expected_identifier!r}"
    )
if info.get("CFBundleExecutable") != "lumina-player":
    raise SystemExit("error: CFBundleExecutable must be lumina-player")
if info.get("LSMinimumSystemVersion") != min_macos:
    raise SystemExit("error: LSMinimumSystemVersion substitution failed")

with open(output_path, "wb") as handle:
    plistlib.dump(info, handle, fmt=plistlib.FMT_XML, sort_keys=False)
PY

if [ -f "$ICON" ]; then
    install -m 644 "$ICON" "$RESOURCES/LuminaPlayer.icns"
else
    echo "warning: icon not found at $ICON; bundle will have no app icon (see assets/macos/README.md)" >&2
fi

for required in LICENSE NOTICE; do
    [ -f "$ROOT/$required" ] || die "required resource not found: $ROOT/$required"
    install -m 644 "$ROOT/$required" "$RESOURCES/$required"
done

if [ -n "$FRAMEWORKS_DIR" ]; then
    mkdir -p "$CONTENTS/Frameworks"
    copied_dylib=0
    shopt -s nullglob
    for dylib in "$FRAMEWORKS_DIR"/*.dylib; do
        install -m 644 "$dylib" "$CONTENTS/Frameworks/$(basename "$dylib")"
        copied_dylib=1
    done
    shopt -u nullglob
    [ "$copied_dylib" -eq 1 ] || die "no *.dylib files found in $FRAMEWORKS_DIR"
    echo "note: copied dylibs unchanged; install_name_tool/rpath fixes and codesigning are not performed by this script" >&2
fi

echo "built unsigned bundle: $APP_DIR"
if [ "$(uname -s)" != "Darwin" ]; then
    echo "note: assembled on $(uname -s); macOS codesigning, bundle validation and launch were not performed" >&2
fi
