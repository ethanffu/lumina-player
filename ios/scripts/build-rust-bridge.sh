#!/usr/bin/env bash
# Xcode Run Script build phase: build liblumina_ios_bridge.a for the active
# SDK/architecture(s) so the Swift app target can link the Rust bridge without
# a prebuilt xcframework. Generated output lands in ios/Frameworks/ (ignored).
#
# UNVERIFIED on the Linux host (no Xcode/Apple SDKs); exercised by the shared
# macOS `ios-simulator` CI job.

set -euo pipefail

die() {
    echo "error: [LuminaPlayer Rust bridge] $*" >&2
    exit 1
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IOS_ROOT="${SRCROOT:-$(cd "$SCRIPT_DIR/.." && pwd)}"
REPO_ROOT="$(cd "$IOS_ROOT/.." && pwd)"

export PATH="$HOME/.cargo/bin:/usr/local/bin:/opt/homebrew/bin:$PATH"

command -v cargo >/dev/null 2>&1 || die "cargo not found on PATH ($PATH). Install Rust or ensure ~/.cargo/bin is available."
[ -f "$REPO_ROOT/Cargo.toml" ] || die "workspace Cargo.toml not found at $REPO_ROOT/Cargo.toml"
[ -f "$REPO_ROOT/crates/lumina-ios-bridge/Cargo.toml" ] || die "bridge manifest not found under $REPO_ROOT"

PLATFORM_NAME="${PLATFORM_NAME:-iphonesimulator}"
ARCHS="${ARCHS:-$(uname -m)}"

triples=()
for arch in $ARCHS; do
    case "$PLATFORM_NAME:$arch" in
        iphoneos:arm64)
            triples+=("aarch64-apple-ios")
            ;;
        iphonesimulator:arm64)
            triples+=("aarch64-apple-ios-sim")
            ;;
        iphonesimulator:x86_64)
            triples+=("x86_64-apple-ios")
            ;;
        *)
            die "unsupported Xcode platform/architecture '$PLATFORM_NAME/$arch' (ARCHS='$ARCHS'); expected iphoneos/arm64 or iphonesimulator/arm64|x86_64"
            ;;
    esac
done
[ "${#triples[@]}" -gt 0 ] || die "no architectures resolved from ARCHS='$ARCHS'"

if command -v rustup >/dev/null 2>&1; then
    installed="$(rustup target list --installed 2>/dev/null || true)"
    for triple in "${triples[@]}"; do
        if ! printf '%s\n' "$installed" | grep -qx "$triple"; then
            echo "==> rustup target add $triple"
            rustup target add "$triple" || die "failed to install Rust target $triple; run: rustup target add $triple"
        fi
    done
fi

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$REPO_ROOT/target}"
mkdir -p "$CARGO_TARGET_DIR"

libs=()
for triple in "${triples[@]}"; do
    echo "==> cargo build --locked -p lumina-ios-bridge --lib --release --target $triple"
    (cd "$REPO_ROOT" && cargo build --locked -p lumina-ios-bridge --lib --release --target "$triple") \
        || die "cargo build failed for $triple (platform=$PLATFORM_NAME archs=$ARCHS)"
    lib="$CARGO_TARGET_DIR/$triple/release/liblumina_ios_bridge.a"
    [ -f "$lib" ] || die "cargo build succeeded but static library not found: $lib"
    libs+=("$lib")
done

OUTPUT_DIR="$IOS_ROOT/Frameworks"
OUTPUT_LIB="$OUTPUT_DIR/liblumina_ios_bridge.a"
mkdir -p "$OUTPUT_DIR"

if [ "${#libs[@]}" -eq 1 ]; then
    cp -f "${libs[0]}" "$OUTPUT_LIB"
else
    command -v lipo >/dev/null 2>&1 || die "lipo is required to combine multiple simulator slices"
    lipo -create "${libs[@]}" -output "$OUTPUT_LIB" || die "lipo failed to create $OUTPUT_LIB"
fi

[ -f "$OUTPUT_LIB" ] || die "failed to produce $OUTPUT_LIB"
echo "==> Built Rust iOS bridge: $OUTPUT_LIB (${triples[*]})"
