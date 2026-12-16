#!/usr/bin/env bash
# Verify that release version metadata stays in sync across:
#   - Cargo.toml ([workspace.package].version)
#   - packaging/arch/PKGBUILD (pkgver)
#   - assets/linux/io.github.ethanffu.LuminaPlayer.metainfo.xml (latest release)
# and, for tag builds, that GITHUB_REF_NAME (with optional leading "v") matches.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TAG=""
CHECK_TAG=0

usage() {
    cat <<'EOF'
Usage: check-release-versions.sh [--root DIR] [--tag TAG]

Verify Cargo.toml, packaging/arch/PKGBUILD, and the AppStream metadata agree
on the release version. When --tag is supplied (or GITHUB_REF_TYPE=tag in CI),
also verify the tag (with optional leading "v") matches that version.
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --root)
            [[ $# -ge 2 ]] || {
                echo "error: --root requires a directory" >&2
                exit 2
            }
            ROOT="$2"
            shift 2
            ;;
        --tag)
            [[ $# -ge 2 ]] || {
                echo "error: --tag requires a value" >&2
                exit 2
            }
            TAG="$2"
            CHECK_TAG=1
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [[ "$CHECK_TAG" -eq 0 && "${GITHUB_REF_TYPE:-}" == "tag" ]]; then
    TAG="${GITHUB_REF_NAME:-}"
    CHECK_TAG=1
fi

CARGO_TOML="$ROOT/Cargo.toml"
PKGBUILD="$ROOT/packaging/arch/PKGBUILD"
METAINFO="$ROOT/assets/linux/io.github.ethanffu.LuminaPlayer.metainfo.xml"

for file in "$CARGO_TOML" "$PKGBUILD" "$METAINFO"; do
    if [[ ! -f "$file" ]]; then
        echo "error: required file not found: $file" >&2
        exit 1
    fi
done

cargo_version="$(awk '
    /^\[/ { in_workspace_package = ($0 == "[workspace.package]"); next }
    in_workspace_package && /^version[[:space:]]*=/ {
        line = $0
        sub(/^version[[:space:]]*=[[:space:]]*"/, "", line)
        sub(/".*$/, "", line)
        print line
        exit
    }
' "$CARGO_TOML")"

pkgbuild_version="$(sed -n 's/^pkgver=//p' "$PKGBUILD" | head -n1)"
pkgbuild_version="$(printf '%s' "$pkgbuild_version" | tr -d "\"' ")"

meta_version="$(sed -n 's/.*<release[^>]*version="\([^"]*\)".*/\1/p' "$METAINFO" | head -n1)"

status=0

if [[ -z "$cargo_version" ]]; then
    echo "error: could not parse [workspace.package].version from $CARGO_TOML" >&2
    status=1
fi
if [[ -z "$pkgbuild_version" ]]; then
    echo "error: could not parse pkgver from $PKGBUILD" >&2
    status=1
fi
if [[ -z "$meta_version" ]]; then
    echo "error: could not parse latest <release version=...> from $METAINFO" >&2
    status=1
fi

if [[ "$status" -ne 0 ]]; then
    exit "$status"
fi

if [[ "$pkgbuild_version" != "$cargo_version" ]]; then
    echo "error: version mismatch: Cargo.toml=$cargo_version, PKGBUILD=$pkgbuild_version" >&2
    status=1
fi
if [[ "$meta_version" != "$cargo_version" ]]; then
    echo "error: version mismatch: Cargo.toml=$cargo_version, metainfo.xml=$meta_version" >&2
    status=1
fi

if [[ "$CHECK_TAG" -eq 1 ]]; then
    if [[ -z "$TAG" ]]; then
        echo "error: tag build is missing GITHUB_REF_NAME/--tag value" >&2
        status=1
    else
        tag_version="${TAG#v}"
        if [[ "$tag_version" != "$cargo_version" ]]; then
            echo "error: version mismatch: Cargo.toml=$cargo_version, tag=$TAG" >&2
            status=1
        fi
    fi
fi

if [[ "$status" -ne 0 ]]; then
    exit "$status"
fi

if [[ "$CHECK_TAG" -eq 1 ]]; then
    echo "version parity OK: Cargo.toml=$cargo_version PKGBUILD=$pkgbuild_version metainfo=$meta_version tag=$TAG"
else
    echo "version parity OK: Cargo.toml=$cargo_version PKGBUILD=$pkgbuild_version metainfo=$meta_version"
fi
