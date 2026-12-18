#!/usr/bin/env bash
# Build the Lumina Player Android P1 shell:
#   1) cross-compile crates/lumina-android-bridge into
#      android/app/src/main/jniLibs/<abi>/ via cargo-ndk;
#   2) optionally run Gradle tasks in android/.
#
# Requirements: Rust + Android rustup target, cargo-ndk, Android NDK r27c+/r28,
# JDK 17, Android SDK platform 35/build-tools 35, and Gradle 8.13 either via a
# bootstrapped wrapper JAR or a system `gradle` on PATH (the wrapper JAR is not
# committed; see android/README.md).
#
# Packaging/signing/Play/F-Droid/16KB policy details are UNVERIFIED; see
# packaging/android/README.md and docs/ANDROID.md.
#
# Usage: packaging/android/build.sh [OPTIONS]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
ANDROID_DIR="$ROOT/android"
JNILIBS_DIR="$ANDROID_DIR/app/src/main/jniLibs"

usage() {
    cat <<'USAGE'
Usage: packaging/android/build.sh [OPTIONS]

Build the Rust JNI bridge for Android and run Gradle app tasks.

Options:
  --abi LIST            Comma-separated Android ABIs for cargo-ndk
                        (default: arm64-v8a; supported: arm64-v8a,
                        armeabi-v7a, x86, x86_64)
  --profile PROFILE     Cargo profile: debug or release (default: debug)
  --task LIST           Comma-separated Gradle tasks
                        (default: :app:assembleDebug for debug,
                        :app:bundleRelease for release)
  --gradle-task LIST    Alias for --task
  --skip-rust           Skip the cargo-ndk bridge build
  --skip-gradle         Skip the Gradle invocation
  -h, --help            Show this help and exit

Environment:
  ANDROID_NDK_HOME / ANDROID_NDK_ROOT / ANDROID_HOME / ANDROID_SDK_ROOT
                        Used by cargo-ndk to locate the Android NDK
  JAVA_HOME             JDK 17+ used by Gradle
  GRADLE_CMD            Optional Gradle executable override (default: wrap
                        gradlew when its JAR exists, else system `gradle`)

The script adds -C link-arg=-Wl,-z,max-page-size=16384 to the per-target
RUSTFLAGS for each selected ABI so the JNI .so is 16KB page-size aligned
(NDK r27c+/r28; verify with llvm-readelf -l after building).

Notes:
  - Both Android Rust crates are workspace members on main; --locked uses the
    workspace Cargo.lock.
  - The Gradle wrapper JAR is not committed. When it is absent the script
    falls back to a system `gradle` on PATH (8.13 + JDK 17 + SDK 35), matching
    the CI command `gradle test lint assembleDebug --no-daemon --stacktrace`.
    Bootstrap the wrapper once with Gradle 8.13+ if desired:
    (cd android && gradle wrapper --gradle-version 8.13 --distribution-type bin).
USAGE
}

die() {
    echo "error: $*" >&2
    exit 1
}

ABIS="arm64-v8a"
PROFILE="debug"
GRADLE_TASKS=""
RUN_RUST=1
RUN_GRADLE=1

while [ "$#" -gt 0 ]; do
    case "$1" in
        -h|--help)
            usage
            exit 0
            ;;
        --abi)
            [ "$#" -ge 2 ] || die "--abi requires a value"
            ABIS="$2"
            shift 2
            ;;
        --profile)
            [ "$#" -ge 2 ] || die "--profile requires a value"
            PROFILE="$2"
            shift 2
            ;;
        --task|--gradle-task)
            [ "$#" -ge 2 ] || die "$1 requires a value"
            GRADLE_TASKS="$2"
            shift 2
            ;;
        --skip-rust)
            RUN_RUST=0
            shift
            ;;
        --skip-gradle)
            RUN_GRADLE=0
            shift
            ;;
        *)
            die "unknown option '$1' (use --help)"
            ;;
    esac
done

case "$PROFILE" in
    debug|release) ;;
    *) die "--profile must be 'debug' or 'release' (got '$PROFILE')" ;;
esac

if [ -z "$GRADLE_TASKS" ]; then
    if [ "$PROFILE" = "release" ]; then
        GRADLE_TASKS=":app:bundleRelease"
    else
        GRADLE_TASKS=":app:assembleDebug"
    fi
fi

if [ "$RUN_RUST" -eq 1 ]; then
    command -v cargo >/dev/null 2>&1 || die "cargo not found; install Rust 1.100+"
    command -v cargo-ndk >/dev/null 2>&1 || \
        die "cargo-ndk not found; install with 'cargo install cargo-ndk --locked' or a pinned prebuilt action"

    if [ -z "${ANDROID_NDK_HOME:-}" ] && [ -z "${ANDROID_NDK_ROOT:-}" ] && \
       [ -z "${ANDROID_HOME:-}" ] && [ -z "${ANDROID_SDK_ROOT:-}" ]; then
        die "set ANDROID_NDK_HOME (or ANDROID_HOME/ANDROID_SDK_ROOT) so cargo-ndk can locate the NDK r27c+/r28"
    fi

    IFS=',' read -r -a ABI_LIST <<< "$ABIS"
    [ "${#ABI_LIST[@]}" -gt 0 ] || die "--abi must name at least one ABI"

    ndk_args=()
    for abi in "${ABI_LIST[@]}"; do
        [ -n "$abi" ] || die "empty ABI entry in --abi '$ABIS'"
        case "$abi" in
            arm64-v8a) triple="aarch64-linux-android" ;;
            armeabi-v7a) triple="armv7-linux-androideabi" ;;
            x86) triple="i686-linux-android" ;;
            x86_64) triple="x86_64-linux-android" ;;
            *) die "unsupported ABI '$abi' (expected arm64-v8a, armeabi-v7a, x86 or x86_64)" ;;
        esac
        ndk_args+=("-t" "$abi")

        # 16KB page-size alignment (Google Play requirement for Android 15+
        # targets; NDK r27c+ supports it, r28 aligns by default). Use the
        # target-specific RUSTFLAGS variable so host build scripts are not
        # given the Android linker flag.
        upper_triple="$(printf '%s' "$triple" | tr 'a-z-' 'A-Z_')"
        flags_var="CARGO_TARGET_${upper_triple}_RUSTFLAGS"
        existing_flags="${!flags_var:-}"
        case " $existing_flags " in
            *"max-page-size=16384"*) ;;
            *)
                if [ -n "$existing_flags" ]; then
                    export "$flags_var=$existing_flags -C link-arg=-Wl,-z,max-page-size=16384"
                else
                    export "$flags_var=-C link-arg=-Wl,-z,max-page-size=16384"
                fi
                ;;
        esac
    done

    mkdir -p "$JNILIBS_DIR"
    cargo_args=(build --locked -p lumina-android-bridge)
    if [ "$PROFILE" = "release" ]; then
        cargo_args+=(--release)
    fi

    echo "+ cargo ndk ${ndk_args[*]} -o $JNILIBS_DIR ${cargo_args[*]}"
    (cd "$ROOT" && cargo ndk "${ndk_args[@]}" -o "$JNILIBS_DIR" "${cargo_args[@]}")
fi

if [ "$RUN_GRADLE" -eq 1 ]; then
    if [ -n "${JAVA_HOME:-}" ]; then
        JAVA_BIN="$JAVA_HOME/bin/java"
    else
        JAVA_BIN="$(command -v java || true)"
    fi
    if [ -z "${JAVA_BIN:-}" ] || [ ! -x "$JAVA_BIN" ]; then
        die "JDK 17+ not found; install a JDK or set JAVA_HOME"
    fi

    if [ -n "${GRADLE_CMD:-}" ]; then
        GRADLE_BIN="$GRADLE_CMD"
        command -v "$GRADLE_BIN" >/dev/null 2>&1 || die "GRADLE_CMD '$GRADLE_BIN' not found"
    elif [ -f "$ANDROID_DIR/gradle/wrapper/gradle-wrapper.jar" ]; then
        [ -x "$ANDROID_DIR/gradlew" ] || die "android/gradlew not found or not executable"
        GRADLE_BIN="$ANDROID_DIR/gradlew"
    elif command -v gradle >/dev/null 2>&1; then
        GRADLE_BIN="$(command -v gradle)"
    else
        die "missing android/gradle/wrapper/gradle-wrapper.jar and no system 'gradle' on PATH; install Gradle 8.13 (JDK 17, SDK 35) or bootstrap the wrapper: (cd android && gradle wrapper --gradle-version 8.13 --distribution-type bin)"
    fi

    IFS=',' read -r -a TASK_LIST <<< "$GRADLE_TASKS"
    [ "${#TASK_LIST[@]}" -gt 0 ] || die "--task must name at least one Gradle task"
    for task in "${TASK_LIST[@]}"; do
        [ -n "$task" ] || die "empty task entry in --task '$GRADLE_TASKS'"
    done

    echo "+ (cd android && ${GRADLE_BIN} ${TASK_LIST[*]})"
    (cd "$ANDROID_DIR" && "$GRADLE_BIN" "${TASK_LIST[@]}")
fi

echo "done"
