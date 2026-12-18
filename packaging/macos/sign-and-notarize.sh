#!/usr/bin/env bash
# Sign and notarize a Lumina Player.app and optional DMG with a Developer ID
# Application certificate and a notarytool keychain profile.
#
# DRAFT / UNVERIFIED: this script has never been executed against Apple's
# signing or notarization services. It performs real codesign/notarytool/
# stapler operations when run on macOS, so only run it when explicitly
# authorized with real owner credentials. It is intentionally NOT invoked by
# the unsigned skeleton in .github/workflows/release-macos.yml; signing,
# notarization, credentials and release publication are owner-deferred.
#
# No secrets are read from or stored in the repository. Create a notarytool
# keychain profile once, interactively, on the signing machine:
#   xcrun notarytool store-credentials "lumina-notary" \
#       --apple-id "<apple-id>" --team-id "<TEAMID>" --password "<app-specific-password>"
#
# Usage:
#   LUMINA_MACOS_SIGN_IDENTITY="Developer ID Application: ... (TEAMID)" \
#   LUMINA_MACOS_NOTARY_PROFILE="lumina-notary" \
#   packaging/macos/sign-and-notarize.sh --app "dist/Lumina Player.app" [--dmg dist/Lumina_Player-<ver>.dmg]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ENTITLEMENTS="$SCRIPT_DIR/entitlements.plist"

usage() {
    cat <<'EOF'
Usage: packaging/macos/sign-and-notarize.sh --app PATH [OPTIONS]

Sign nested dylibs/helpers first, then the app bundle with hardened runtime,
submit to Apple's notary service with --wait, staple the ticket and verify.

Required (flag or environment variable):
  --identity "Developer ID Application: ... (TEAMID)"
      or LUMINA_MACOS_SIGN_IDENTITY
  --keychain-profile NAME
      or LUMINA_MACOS_NOTARY_PROFILE
      (created beforehand with: xcrun notarytool store-credentials NAME ...)

Other options:
  --app PATH              Path to "Lumina Player.app" (required)
  --dmg PATH              Optional DMG to sign, submit and staple instead of
                          zipping the app for notarization
  --entitlements PATH     Entitlements plist (default: packaging/macos/entitlements.plist)
  -h, --help              Show this help and exit

Refuses to run without a Developer ID Application identity and a notarytool
keychain profile. Requires macOS with codesign, xcrun notarytool, stapler,
security, ditto and spctl. No network or signing happens on non-macOS hosts.
EOF
}

die() {
    echo "error: $*" >&2
    exit 1
}

APP=""
DMG=""
IDENTITY="${LUMINA_MACOS_SIGN_IDENTITY:-}"
PROFILE="${LUMINA_MACOS_NOTARY_PROFILE:-}"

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
        --dmg)
            [ "$#" -ge 2 ] || die "--dmg requires a path"
            DMG="$2"
            shift 2
            ;;
        --identity)
            [ "$#" -ge 2 ] || die "--identity requires a value"
            IDENTITY="$2"
            shift 2
            ;;
        --keychain-profile)
            [ "$#" -ge 2 ] || die "--keychain-profile requires a value"
            PROFILE="$2"
            shift 2
            ;;
        --entitlements)
            [ "$#" -ge 2 ] || die "--entitlements requires a path"
            ENTITLEMENTS="$2"
            shift 2
            ;;
        *)
            die "unknown argument: $1 (use --help for usage)"
            ;;
    esac
done

[ -n "$APP" ] || die "--app PATH is required"
[ -n "$IDENTITY" ] || die "Developer ID identity is required: pass --identity or set LUMINA_MACOS_SIGN_IDENTITY"
[ -n "$PROFILE" ] || die "notarytool keychain profile is required: pass --keychain-profile or set LUMINA_MACOS_NOTARY_PROFILE"
case "$IDENTITY" in
    "Developer ID Application:"*) ;;
    *) die "--identity must be a 'Developer ID Application: ...' certificate (got '$IDENTITY')" ;;
esac
case "$IDENTITY" in
    *@@*|*"<"*|*">"*) die "identity looks like a placeholder; supply the real Developer ID Application certificate name" ;;
esac
case "$PROFILE" in
    *@@*|*"<"*|*">"*) die "keychain profile looks like a placeholder; supply the real notarytool profile name" ;;
esac

if [ "$(uname -s)" != "Darwin" ]; then
    die "sign-and-notarize.sh requires macOS; current OS is $(uname -s). Signing and notarization are unverified here."
fi

for tool in codesign xcrun security ditto spctl; do
    command -v "$tool" >/dev/null 2>&1 || die "required macOS tool not found: $tool"
done

[ -d "$APP" ] || die "app bundle not found: $APP"
[ -f "$APP/Contents/Info.plist" ] || die "not an app bundle (missing Info.plist): $APP"
[ -f "$ENTITLEMENTS" ] || die "entitlements file not found: $ENTITLEMENTS"

if ! security find-identity -v -p codesigning | grep -F "$IDENTITY" >/dev/null 2>&1; then
    die "codesigning identity not found in keychain: $IDENTITY (run 'security find-identity -v -p codesigning')"
fi

if [ -n "$DMG" ]; then
    [ -f "$DMG" ] || die "DMG not found: $DMG"
fi

sign_nested() {
    local target="$1"
    echo "==> codesign nested: $target"
    codesign --force --timestamp --options runtime --sign "$IDENTITY" "$target"
}

sign_nested_dylibs() {
    local dir="$1"
    [ -d "$dir" ] || return 0
    while IFS= read -r -d '' item; do
        sign_nested "$item"
    done < <(find "$dir" -type f \( -name '*.dylib' -o -name '*.so' \) -print0)
}

sign_helper_executables() {
    local dir="$1"
    [ -d "$dir" ] || return 0
    while IFS= read -r -d '' item; do
        sign_nested "$item"
    done < <(find "$dir" -type f -perm -111 -print0)
}

# 1. Nested code first: bundled dylibs, then helper executables.
sign_nested_dylibs "$APP/Contents/Frameworks"
sign_nested_dylibs "$APP/Contents/PlugIns"
sign_helper_executables "$APP/Contents/Helpers"

# 2. Sign the app bundle itself with hardened runtime and entitlements.
echo "==> codesign app: $APP"
codesign \
    --force \
    --timestamp \
    --options runtime \
    --entitlements "$ENTITLEMENTS" \
    --sign "$IDENTITY" \
    "$APP"

echo "==> verify signature"
codesign --verify --deep --strict --verbose=2 "$APP"

if [ -n "$DMG" ]; then
    # 3a. Sign, notarize, staple and assess the DMG.
    echo "==> codesign DMG: $DMG"
    codesign --force --timestamp --sign "$IDENTITY" "$DMG"

    echo "==> submit DMG for notarization (--wait)"
    xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait

    echo "==> staple DMG"
    xcrun stapler staple "$DMG"
    xcrun stapler validate "$DMG"
    spctl --assess --type open --context context:primary-signature -v "$DMG"
else
    # 3b. Notarize a zip of the app, then staple the app bundle.
    WORK="$(mktemp -d "${TMPDIR:-/tmp}/lumina-notarize.XXXXXX")"
    trap 'rm -rf "$WORK"' EXIT
    ZIP="$WORK/Lumina Player.zip"
    ditto -c -k --keepParent "$APP" "$ZIP"

    echo "==> submit app archive for notarization (--wait)"
    xcrun notarytool submit "$ZIP" --keychain-profile "$PROFILE" --wait

    echo "==> staple app"
    xcrun stapler staple "$APP"
    xcrun stapler validate "$APP"
    spctl --assess --type execute -v "$APP"
fi

echo "signing, notarization and stapling succeeded for: ${DMG:-$APP}"
