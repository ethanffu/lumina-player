#!/usr/bin/env bash
# DRAFT / UNVERIFIED: import an Apple signing certificate and provisioning
# profile from CI secrets for a gated iOS archive job. This script has never
# been executed against a real Apple Developer account or macOS runner.
#
# Only referenced by the opt-in archive-testflight job in
# .github/workflows/release-ios.yml when IOS_SIGNING_ENABLED == 'true'.
# Never commit certificates, profiles or passwords. This script never prints
# secret values.
#
# Required environment variables (populated from GitHub Actions secrets):
#   IOS_CERT_P12_BASE64                  base64-encoded Apple Distribution .p12
#   IOS_CERT_PASSWORD                    password for the .p12
#   IOS_PROVISIONING_PROFILE_BASE64      base64-encoded .mobileprovision
#   IOS_TEAM_ID                          Apple Developer Team ID
#
# Usage: packaging/ios/import-signing.sh [--help]

set -euo pipefail

usage() {
    cat <<'EOF'
Usage: packaging/ios/import-signing.sh [--help]

Imports a base64-encoded Apple Distribution certificate (.p12) into a temporary
keychain under $RUNNER_TEMP (or a private mktemp directory) and installs a
base64-encoded provisioning profile into
~/Library/MobileDevice/Provisioning Profiles.

Reads only environment variables (never values from the repository):
  IOS_CERT_P12_BASE64
  IOS_CERT_PASSWORD
  IOS_PROVISIONING_PROFILE_BASE64
  IOS_TEAM_ID

Writes the keychain path and profile UUID to $GITHUB_ENV when present
(IOS_SIGNING_KEYCHAIN, IOS_PROVISIONING_PROFILE_UUID) for later archive steps.
Secret values are never echoed.

Requires macOS with security, xcodebuild, plutil and base64.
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

[ "$(uname -s)" = "Darwin" ] || die "import-signing.sh requires macOS; current OS is $(uname -s). Signing is unverified here."

for var in IOS_CERT_P12_BASE64 IOS_CERT_PASSWORD IOS_PROVISIONING_PROFILE_BASE64 IOS_TEAM_ID; do
    if [ -z "${!var:-}" ]; then
        die "required environment variable $var is not set (populate it from repository secrets)"
    fi
done

case "$IOS_TEAM_ID" in
    YOUR_*|*@@*|*"<"*|*">"*)
        die "IOS_TEAM_ID looks like a placeholder; supply the real Apple Developer Team ID"
        ;;
esac

for tool in security xcodebuild plutil base64 openssl; do
    command -v "$tool" >/dev/null 2>&1 || die "required macOS tool not found: $tool"
done

WORK_DIR="$(mktemp -d "${RUNNER_TEMP:-/tmp}/lumina-ios-signing.XXXXXX")"
chmod 700 "$WORK_DIR"

cleanup() {
    # Remove decoded secret material; keep the imported keychain for the rest
    # of the CI job (runner temp is discarded when the job ends).
    rm -f "$WORK_DIR/cert.p12" "$WORK_DIR/profile.mobileprovision"
}
trap cleanup EXIT

P12_PATH="$WORK_DIR/cert.p12"
PROFILE_PATH="$WORK_DIR/profile.mobileprovision"
KEYCHAIN_PATH="$WORK_DIR/lumina-signing.keychain-db"

# Decode without echoing secret values.
printf '%s' "$IOS_CERT_P12_BASE64" | base64 -D > "$P12_PATH"
printf '%s' "$IOS_PROVISIONING_PROFILE_BASE64" | base64 -D > "$PROFILE_PATH"
chmod 600 "$P12_PATH" "$PROFILE_PATH"
[ -s "$P12_PATH" ] || die "decoded certificate .p12 is empty"
[ -s "$PROFILE_PATH" ] || die "decoded provisioning profile is empty"

KEYCHAIN_PASSWORD="$(openssl rand -hex 24)"
security create-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN_PATH" >/dev/null
security set-keychain-settings -lut 21600 "$KEYCHAIN_PATH"
security unlock-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN_PATH"

security import "$P12_PATH" \
    -k "$KEYCHAIN_PATH" \
    -P "$IOS_CERT_PASSWORD" \
    -T /usr/bin/codesign \
    -T /usr/bin/security >/dev/null
security set-key-partition-list \
    -S apple-tool:,apple:,codesign: \
    -s \
    -k "$KEYCHAIN_PASSWORD" \
    "$KEYCHAIN_PATH" >/dev/null

# Add the temporary keychain to the user search list ahead of existing ones.
EXISTING_KEYCHAINS="$(security list-keychains -d user | tr -d '"')"
# shellcheck disable=SC2086 # word splitting is intended for the keychain list
security list-keychains -d user -s "$KEYCHAIN_PATH" $EXISTING_KEYCHAINS >/dev/null

PROFILE_DIR="$HOME/Library/MobileDevice/Provisioning Profiles"
mkdir -p "$PROFILE_DIR"
PROFILE_UUID="$(security cms -D -i "$PROFILE_PATH" | plutil -extract UUID raw - 2>/dev/null || true)"
[ -n "$PROFILE_UUID" ] || die "could not extract UUID from provisioning profile"
install -m 600 "$PROFILE_PATH" "$PROFILE_DIR/$PROFILE_UUID.mobileprovision"

if [ -n "${GITHUB_ENV:-}" ]; then
    {
        echo "IOS_SIGNING_KEYCHAIN=$KEYCHAIN_PATH"
        echo "IOS_PROVISIONING_PROFILE_UUID=$PROFILE_UUID"
    } >> "$GITHUB_ENV"
fi

echo "==> Imported signing certificate and provisioning profile ($PROFILE_UUID); secret values were not printed."
