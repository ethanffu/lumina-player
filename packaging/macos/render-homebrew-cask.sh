#!/usr/bin/env bash
# Render the Homebrew cask template for Lumina Player from a release version and
# DMG SHA-256 (or local DMG file). Manual owner preparation step only.
#
# This script does NOT sign, notarize, upload, create or push to a Homebrew tap,
# read secrets, or access the network. Publishing a rendered cask requires owner
# approval plus a signed-and-notarized DMG; see docs/MACOS.md.
#
# Usage: packaging/macos/render-homebrew-cask.sh --version VERSION \
#            (--sha256 SHA256 | --dmg PATH) [OPTIONS]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TEMPLATE="$SCRIPT_DIR/homebrew/lumina-player.rb.template"

usage() {
    cat <<'EOF'
Usage: packaging/macos/render-homebrew-cask.sh --version VERSION (--sha256 SHA256 | --dmg PATH) [OPTIONS]

Render a Homebrew cask file from the template (prints to stdout by default).
Manual owner preparation only: no network access, signing, upload or tap push.

Required:
  --version STR    Release version (for example 0.1.0)
  --sha256 HEX     SHA-256 of the release DMG (64 hex characters)
  --dmg PATH       Or compute the SHA-256 from a local DMG file instead

Options:
  --url URL        DMG download URL
                   (default: https://github.com/ethanffu/lumina-player/releases/download/v<VERSION>/Lumina_Player-<VERSION>.dmg)
  --out PATH       Write the rendered cask to PATH instead of stdout
  -h, --help       Show this help and exit

The rendered output is not committed or published by this script. Validate cask
syntax on macOS/Ruby (`ruby -c`) and verify zap paths before any tap publication.
EOF
}

die() {
    echo "error: $*" >&2
    exit 1
}

VERSION=""
SHA256=""
DMG=""
URL=""
OUT=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --version)
            [ "$#" -ge 2 ] || die "--version requires a value"
            VERSION="$2"
            shift 2
            ;;
        --sha256)
            [ "$#" -ge 2 ] || die "--sha256 requires a value"
            SHA256="$2"
            shift 2
            ;;
        --dmg)
            [ "$#" -ge 2 ] || die "--dmg requires a path"
            DMG="$2"
            shift 2
            ;;
        --url)
            [ "$#" -ge 2 ] || die "--url requires a value"
            URL="$2"
            shift 2
            ;;
        --out|--output)
            [ "$#" -ge 2 ] || die "$1 requires a path"
            OUT="$2"
            shift 2
            ;;
        *)
            die "unknown argument: $1 (use --help for usage)"
            ;;
    esac
done

[ -n "$VERSION" ] || die "--version is required"
case "$VERSION" in
    *[!0-9A-Za-z._-]*) die "invalid --version '$VERSION'; use letters, digits, '.', '_' or '-'" ;;
esac
[ -f "$TEMPLATE" ] || die "cask template not found: $TEMPLATE"
command -v python3 >/dev/null 2>&1 || die "python3 is required to render the cask template"

if [ -n "$SHA256" ] && [ -n "$DMG" ]; then
    die "pass either --sha256 or --dmg, not both"
fi
if [ -z "$SHA256" ] && [ -z "$DMG" ]; then
    die "one of --sha256 or --dmg is required"
fi
if [ -n "$DMG" ]; then
    [ -f "$DMG" ] || die "DMG not found: $DMG"
    if command -v shasum >/dev/null 2>&1; then
        SHA256="$(shasum -a 256 "$DMG" | awk '{print $1}')"
    elif command -v sha256sum >/dev/null 2>&1; then
        SHA256="$(sha256sum "$DMG" | awk '{print $1}')"
    else
        die "neither shasum nor sha256sum is available to hash $DMG"
    fi
fi
SHA256="$(printf '%s' "$SHA256" | tr '[:upper:]' '[:lower:]')"
case "$SHA256" in
    *[!0-9a-f]*|"") die "invalid SHA-256 '$SHA256'; expected 64 hex characters" ;;
esac
[ "${#SHA256}" -eq 64 ] || die "invalid SHA-256 length (${#SHA256}); expected 64 hex characters"

if [ -z "$URL" ]; then
    URL="https://github.com/ethanffu/lumina-player/releases/download/v${VERSION}/Lumina_Player-${VERSION}.dmg"
fi
case "$URL" in
    https://*) ;;
    *) die "--url must start with https:// (got '$URL')" ;;
esac
case "$URL" in
    *@@*|*\"*|*\\*|*" "*|*$'\t'*|*$'\n'*) die "--url contains unsupported characters" ;;
esac

WORK_TMP=""
cleanup() {
    if [ -n "$WORK_TMP" ]; then
        rm -f "$WORK_TMP"
    fi
}
trap cleanup EXIT

if [ -n "$OUT" ]; then
    OUT_DIR="$(dirname "$OUT")"
    mkdir -p "$OUT_DIR"
    OUT_DIR="$(cd "$OUT_DIR" && pwd)"
    OUT="$OUT_DIR/$(basename "$OUT")"
fi

WORK_TMP="$(mktemp "${TMPDIR:-/tmp}/lumina-cask.XXXXXX")"
python3 - "$TEMPLATE" "$WORK_TMP" "$VERSION" "$SHA256" "$URL" <<'PY'
import re
import sys

template_path, output_path, version, sha256, url = sys.argv[1:6]
with open(template_path, encoding="utf-8") as handle:
    rendered = handle.read()

replacements = {
    "@@VERSION@@": version,
    "@@DMG_URL@@": url,
    "@@SHA256@@": sha256,
}
for token, value in replacements.items():
    if "@@" in value:
        raise SystemExit(f"error: replacement for {token} must not contain @@ placeholder tokens")
    rendered = rendered.replace(token, value)
leftover = sorted(set(re.findall(r"@@[A-Z0-9_]+@@", rendered)))
if leftover:
    raise SystemExit(f"error: unsubstituted cask template tokens: {', '.join(leftover)}")
with open(output_path, "w", encoding="utf-8") as handle:
    handle.write(rendered)
PY

if command -v ruby >/dev/null 2>&1; then
    ruby -c "$WORK_TMP" >/dev/null || die "rendered cask failed ruby -c syntax check"
else
    echo "note: ruby not found; rendered cask Ruby syntax check was skipped" >&2
fi

if [ -n "$OUT" ]; then
    install -m 644 "$WORK_TMP" "$OUT"
    echo "rendered cask: $OUT" >&2
else
    cat "$WORK_TMP"
fi
