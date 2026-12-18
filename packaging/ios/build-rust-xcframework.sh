#!/usr/bin/env bash
# Build the Lumina Player iOS Rust bridge static library for device and
# simulator and assemble ios/Frameworks/LuminaIOSBridge.xcframework.
#
# DRAFT / UNVERIFIED: this script calls Rust iOS cross-compilation targets and
# xcodebuild -create-xcframework, so it only runs on macOS with Xcode and the
# iOS Rust targets installed. On Linux only `bash -n` is checked; it is never
# executed here.
#
# Usage: packaging/ios/build-rust-xcframework.sh [--help]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BRIDGE_MANIFEST="$ROOT/crates/lumina-ios-bridge/Cargo.toml"
HEADERS="$ROOT/crates/lumina-ios-bridge/include"
OUTPUT="$ROOT/ios/Frameworks/LuminaIOSBridge.xcframework"

# Both iOS crates are root workspace members (Compass PR #86); keep build
# artifacts under the repo target directory shared with the root workspace.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

DEVICE_TARGET="aarch64-apple-ios"
SIM_TARGET="aarch64-apple-ios-sim"
X86_64_SIM_TARGET="x86_64-apple-ios"

usage() {
    cat <<'EOF'
Usage: packaging/ios/build-rust-xcframework.sh [--help]

Builds workspace member lumina-ios-bridge (--locked) as a release static
library for:
  - aarch64-apple-ios      (device slice)
  - aarch64-apple-ios-sim  (Apple Silicon simulator slice)
and, when the x86_64-apple-ios target and `lipo` are available, optionally lips
x86_64 + arm64 simulator slices into one fat simulator library.

Assembles ios/Frameworks/LuminaIOSBridge.xcframework with the hand-written
header from crates/lumina-ios-bridge/include.

Requires macOS with `xcodebuild`, Cargo/rustup and the installed Rust targets:
  rustup target add aarch64-apple-ios aarch64-apple-ios-sim

No signing, secrets or upload happen here. Existing output at
ios/Frameworks/LuminaIOSBridge.xcframework is replaced.
EOF
}

die() {
    echo "error: $*" >&2
    exit 1
}

if [ "${1:-}" = "-h" ] || [ "${1:-}" = "--help" ]; then
    usage
    exit 0
fi
if [ "$#" -gt 0 ]; then
    die "unexpected argument: $1 (use --help)"
fi

command -v cargo >/dev/null 2>&1 || die "cargo is required (install Rust >= 1.100)"
command -v xcodebuild >/dev/null 2>&1 || die "xcodebuild is required; run this script on macOS with Xcode 16+"
[ -f "$BRIDGE_MANIFEST" ] || die "bridge manifest not found: $BRIDGE_MANIFEST"
[ -f "$HEADERS/lumina_ios_bridge.h" ] || die "bridge header not found: $HEADERS/lumina_ios_bridge.h"

target_installed() {
    local target="$1"
    if command -v rustup >/dev/null 2>&1; then
        rustup target list --installed 2>/dev/null | grep -qx "$target"
    else
        # Without rustup we cannot query installed targets; let cargo build
        # report a missing sysroot clearly.
        return 0
    fi
}

require_target() {
    local target="$1"
    if ! target_installed "$target"; then
        die "Rust target $target is not installed; run: rustup target add $target"
    fi
}

require_target "$DEVICE_TARGET"
require_target "$SIM_TARGET"

build_staticlib() {
    local target="$1"
    echo "==> cargo build --locked -p lumina-ios-bridge --lib --release --target $target"
    cargo build \
        --manifest-path "$ROOT/Cargo.toml" \
        --locked \
        -p lumina-ios-bridge \
        --release \
        --lib \
        --target "$target"
}

build_staticlib "$DEVICE_TARGET"
build_staticlib "$SIM_TARGET"

DEVICE_LIB="$CARGO_TARGET_DIR/$DEVICE_TARGET/release/liblumina_ios_bridge.a"
SIM_LIB="$CARGO_TARGET_DIR/$SIM_TARGET/release/liblumina_ios_bridge.a"
[ -f "$DEVICE_LIB" ] || die "device static library not found: $DEVICE_LIB"
[ -f "$SIM_LIB" ] || die "simulator static library not found: $SIM_LIB"

if command -v lipo >/dev/null 2>&1 && target_installed "$X86_64_SIM_TARGET"; then
    echo "==> optional x86_64 simulator slice detected; building and lipo-ing"
    build_staticlib "$X86_64_SIM_TARGET"
    X86_SIM_LIB="$CARGO_TARGET_DIR/$X86_64_SIM_TARGET/release/liblumina_ios_bridge.a"
    [ -f "$X86_SIM_LIB" ] || die "x86_64 simulator static library not found: $X86_SIM_LIB"
    FAT_DIR="$CARGO_TARGET_DIR/ios-sim-fat"
    mkdir -p "$FAT_DIR"
    SIM_FAT_LIB="$FAT_DIR/liblumina_ios_bridge.a"
    lipo -create "$SIM_LIB" "$X86_SIM_LIB" -output "$SIM_FAT_LIB"
    SIM_LIB="$SIM_FAT_LIB"
else
    echo "==> x86_64 simulator slice skipped (target or lipo unavailable); arm64 simulator only"
fi

mkdir -p "$(dirname "$OUTPUT")"
rm -rf "$OUTPUT"

echo "==> xcodebuild -create-xcframework -> $OUTPUT"
xcodebuild -create-xcframework \
    -library "$DEVICE_LIB" \
    -headers "$HEADERS" \
    -library "$SIM_LIB" \
    -headers "$HEADERS" \
    -output "$OUTPUT"

[ -d "$OUTPUT" ] || die "xcframework was not created: $OUTPUT"
echo "==> Created $OUTPUT (device: $DEVICE_LIB; simulator: $SIM_LIB)"
