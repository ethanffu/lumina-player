#!/usr/bin/env bash
# Verify that release version metadata stays in sync across:
#   - Cargo.toml ([workspace.package].version)
#   - packaging/arch/PKGBUILD (pkgver)
#   - assets/linux/io.github.ethanffu.LuminaPlayer.metainfo.xml (latest release)
#   - assets/windows/lumina-player.rc (VERSIONINFO FILEVERSION/PRODUCTVERSION and
#     "FileVersion"/"ProductVersion" strings, matching
#     packaging/windows/check-version-parity.sh)
#   - android/app/build.gradle.kts (versionName and versionCode)
# and, for tag builds, that GITHUB_REF_NAME (with optional leading "v") matches.
#
# Windows VERSIONINFO stores numeric MAJOR,MINOR,PATCH,0 fields, so the Cargo
# workspace version must be MAJOR.MINOR.PATCH (same rule as the Windows
# packaging parity script).
#
# Android versionName must match the Cargo workspace version. The repository
# does not document a mapping from Cargo semver to Android versionCode or a
# bump policy (the current declared value is versionCode = 1 for 0.1.0), so
# this script only requires a positive integer versionCode instead of
# inventing an undocumented bump formula.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TAG=""
CHECK_TAG=0

usage() {
    cat <<'EOF'
Usage: check-release-versions.sh [--root DIR] [--tag TAG]

Verify Cargo.toml, packaging/arch/PKGBUILD, AppStream metadata, the Windows
resource VERSIONINFO, and Android Gradle version metadata agree on the release
version. When --tag is supplied (or GITHUB_REF_TYPE=tag in CI), also verify the
tag (with optional leading "v") matches that version.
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
RC_FILE="$ROOT/assets/windows/lumina-player.rc"
ANDROID_GRADLE="$ROOT/android/app/build.gradle.kts"

for file in "$CARGO_TOML" "$PKGBUILD" "$METAINFO" "$RC_FILE" "$ANDROID_GRADLE"; do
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

rc_fileversion="$(sed -n 's/^[[:space:]]*FILEVERSION[[:space:]]\{1,\}\([0-9,]*\).*/\1/p' "$RC_FILE" | head -n1)"
rc_productversion="$(sed -n 's/^[[:space:]]*PRODUCTVERSION[[:space:]]\{1,\}\([0-9,]*\).*/\1/p' "$RC_FILE" | head -n1)"
rc_fileversion_str="$(sed -n 's/^[[:space:]]*VALUE[[:space:]]\{1,\}"FileVersion"[[:space:]]*,[[:space:]]*"\([^"]*\)".*/\1/p' "$RC_FILE" | head -n1)"
rc_productversion_str="$(sed -n 's/^[[:space:]]*VALUE[[:space:]]\{1,\}"ProductVersion"[[:space:]]*,[[:space:]]*"\([^"]*\)".*/\1/p' "$RC_FILE" | head -n1)"

android_version_name="$(sed -n 's/^[[:space:]]*versionName[[:space:]]*=[[:space:]]*"\([^"]*\)"[[:space:]]*$/\1/p' "$ANDROID_GRADLE" | head -n1)"
android_version_code="$(sed -n 's/^[[:space:]]*versionCode[[:space:]]*=[[:space:]]*\([0-9][0-9]*\)[[:space:]]*$/\1/p' "$ANDROID_GRADLE" | head -n1)"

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
if [[ -z "$rc_fileversion" ]]; then
    echo "error: could not parse lumina-player.rc FILEVERSION from $RC_FILE" >&2
    status=1
fi
if [[ -z "$rc_productversion" ]]; then
    echo "error: could not parse lumina-player.rc PRODUCTVERSION from $RC_FILE" >&2
    status=1
fi
if [[ -z "$rc_fileversion_str" ]]; then
    echo "error: could not parse lumina-player.rc FileVersion string from $RC_FILE" >&2
    status=1
fi
if [[ -z "$rc_productversion_str" ]]; then
    echo "error: could not parse lumina-player.rc ProductVersion string from $RC_FILE" >&2
    status=1
fi
if [[ -z "$android_version_name" ]]; then
    echo "error: could not parse android versionName from $ANDROID_GRADLE" >&2
    status=1
fi
if [[ -z "$android_version_code" ]]; then
    echo "error: could not parse android versionCode from $ANDROID_GRADLE" >&2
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

expected_fileversion=""
if [[ "$cargo_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    expected_fileversion="$(printf '%s' "$cargo_version" | tr '.' ',')"
    expected_fileversion="${expected_fileversion},0"
else
    echo "error: Windows packaging requires a MAJOR.MINOR.PATCH Cargo version, got: $cargo_version" >&2
    status=1
fi

if [[ -n "$expected_fileversion" ]]; then
    check_rc_value() {
        local label="$1"
        local actual="$2"
        local expected="$3"
        if [[ "$actual" != "$expected" ]]; then
            echo "error: Windows version mismatch: $label=$actual, expected $expected" >&2
            status=1
        fi
    }

    check_rc_value "lumina-player.rc FILEVERSION" "$rc_fileversion" "$expected_fileversion"
    check_rc_value "lumina-player.rc PRODUCTVERSION" "$rc_productversion" "$expected_fileversion"
    check_rc_value "lumina-player.rc FileVersion" "$rc_fileversion_str" "$cargo_version"
    check_rc_value "lumina-player.rc ProductVersion" "$rc_productversion_str" "$cargo_version"
fi

if [[ "$android_version_name" != "$cargo_version" ]]; then
    echo "error: version mismatch: Cargo.toml=$cargo_version, Android versionName=$android_version_name" >&2
    status=1
fi
if [[ ! "$android_version_code" =~ ^[1-9][0-9]*$ ]]; then
    echo "error: invalid Android versionCode from $ANDROID_GRADLE: $android_version_code (expected a positive integer; no Cargo-semver mapping is defined in the repository)" >&2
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
    echo "version parity OK: Cargo.toml=$cargo_version PKGBUILD=$pkgbuild_version metainfo=$meta_version windows=$rc_fileversion android=$android_version_name androidCode=$android_version_code tag=$TAG"
else
    echo "version parity OK: Cargo.toml=$cargo_version PKGBUILD=$pkgbuild_version metainfo=$meta_version windows=$rc_fileversion android=$android_version_name androidCode=$android_version_code"
fi
