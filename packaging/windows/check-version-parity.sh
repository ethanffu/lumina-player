#!/usr/bin/env bash
# Verify Windows packaging version metadata stays in sync with the Cargo
# workspace version:
#   - Cargo.toml ([workspace.package].version, MAJOR.MINOR.PATCH)
#   - assets/windows/lumina-player.rc (FILEVERSION/PRODUCTVERSION and strings)
#   - assets/windows/lumina-player.manifest (assemblyIdentity version)
# and, for tag builds, that GITHUB_REF_NAME (with optional leading "v") matches.
#
# This is a Windows-packaging-local check; the shared repository version
# parity script (`.github/scripts/check-release-versions.sh`, Anchor-owned)
# remains unchanged.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TAG=""
CHECK_TAG=0
PRINT_VERSION=0

usage() {
    cat <<'EOF'
Usage: check-version-parity.sh [--root DIR] [--tag TAG] [--print-version]

Verify Cargo.toml, assets/windows/lumina-player.rc and
assets/windows/lumina-player.manifest agree on the Windows package version.
Windows packaging requires a three-part MAJOR.MINOR.PATCH Cargo version.
When --tag is supplied (or GITHUB_REF_TYPE=tag in CI), also verify the tag
(with optional leading "v") matches that version.

--print-version prints the resolved Cargo workspace version and exits.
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
        --print-version)
            PRINT_VERSION=1
            shift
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

if [[ "$PRINT_VERSION" -eq 0 && "$CHECK_TAG" -eq 0 && "${GITHUB_REF_TYPE:-}" == "tag" ]]; then
    TAG="${GITHUB_REF_NAME:-}"
    CHECK_TAG=1
fi

CARGO_TOML="$ROOT/Cargo.toml"
RC_FILE="$ROOT/assets/windows/lumina-player.rc"
MANIFEST_FILE="$ROOT/assets/windows/lumina-player.manifest"

if [[ ! -f "$CARGO_TOML" ]]; then
    echo "error: required file not found: $CARGO_TOML" >&2
    exit 1
fi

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

if [[ -z "$cargo_version" ]]; then
    echo "error: could not parse [workspace.package].version from $CARGO_TOML" >&2
    exit 1
fi

if [[ ! "$cargo_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "error: Windows packaging requires a MAJOR.MINOR.PATCH Cargo version, got: $cargo_version" >&2
    exit 1
fi

if [[ "$PRINT_VERSION" -eq 1 ]]; then
    printf '%s\n' "$cargo_version"
    exit 0
fi

for file in "$RC_FILE" "$MANIFEST_FILE"; do
    if [[ ! -f "$file" ]]; then
        echo "error: required file not found: $file" >&2
        exit 1
    fi
done

expected_fileversion="$(printf '%s' "$cargo_version" | tr '.' ',')"
expected_fileversion="${expected_fileversion},0"
expected_quadversion="${cargo_version}.0"

rc_fileversion="$(sed -n 's/^FILEVERSION[[:space:]]\{1,\}\([0-9,]*\).*/\1/p' "$RC_FILE" | head -n1)"
rc_productversion="$(sed -n 's/^PRODUCTVERSION[[:space:]]\{1,\}\([0-9,]*\).*/\1/p' "$RC_FILE" | head -n1)"
rc_fileversion_str="$(sed -n 's/.*VALUE "FileVersion", "\([^"]*\)".*/\1/p' "$RC_FILE" | head -n1)"
rc_productversion_str="$(sed -n 's/.*VALUE "ProductVersion", "\([^"]*\)".*/\1/p' "$RC_FILE" | head -n1)"
manifest_version="$(sed -n '/<assemblyIdentity/,/>/p' "$MANIFEST_FILE" | sed -n 's/.*version="\([^"]*\)".*/\1/p' | head -n1)"

status=0

check_value() {
    local label="$1"
    local actual="$2"
    local expected="$3"
    if [[ -z "$actual" ]]; then
        echo "error: could not parse $label" >&2
        status=1
    elif [[ "$actual" != "$expected" ]]; then
        echo "error: Windows version mismatch: $label=$actual, expected $expected" >&2
        status=1
    fi
}

check_value "lumina-player.rc FILEVERSION" "$rc_fileversion" "$expected_fileversion"
check_value "lumina-player.rc PRODUCTVERSION" "$rc_productversion" "$expected_fileversion"
check_value "lumina-player.rc FileVersion" "$rc_fileversion_str" "$cargo_version"
check_value "lumina-player.rc ProductVersion" "$rc_productversion_str" "$cargo_version"
check_value "lumina-player.manifest version" "$manifest_version" "$expected_quadversion"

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
    echo "Windows version parity OK: Cargo.toml=$cargo_version rc=$rc_fileversion manifest=$manifest_version tag=$TAG"
else
    echo "Windows version parity OK: Cargo.toml=$cargo_version rc=$rc_fileversion manifest=$manifest_version"
fi
