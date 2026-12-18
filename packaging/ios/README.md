# iOS/iPadOS packaging skeleton

Status: P0 draft (unsigned by default). Everything that runs `xcodebuild`,
`rustc --target *-apple-ios*`, `lipo` or Apple signing is **UNVERIFIED** on
this Linux host. Only `bash -n`, plist parsing and Rust host tests are verified
locally. See [`docs/IOS.md`](../../docs/IOS.md) for architecture, capability
matrix, roadmap and owner prerequisites.

## Layout

```text
packaging/ios/
├── build-rust-xcframework.sh   # device + simulator staticlib -> xcframework
├── import-signing.sh           # draft: import cert/profile secrets on macOS
├── ExportOptions.plist         # draft export options template (YOUR_TEAM_ID)
└── README.md                   # this file
```

Related paths:

- `crates/lumina-ios-bridge/**` — C ABI/JSON static library
  (`liblumina_ios_bridge.a`) and `include/lumina_ios_bridge.h`.
- `ios/**` — universal Xcode app target, SwiftUI shell and local
  `LuminaCoreKit` Swift package.
- `.github/workflows/release-ios.yml` — draft workflow gated off by default.

## Building the Rust xcframework (macOS only; UNVERIFIED)

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
# optional Intel simulator support (lipo picks it up when installed):
# rustup target add x86_64-apple-ios
packaging/ios/build-rust-xcframework.sh
```

The script:

1. Verifies `cargo`, `xcodebuild`, the bridge manifest/header and the required
   Rust iOS targets, failing with an actionable `rustup target add ...` message
   when missing.
2. Builds `crates/lumina-ios-bridge` as a release static library via
   `--manifest-path crates/lumina-ios-bridge/Cargo.toml --release --lib
   --target <triple>` with `CARGO_TARGET_DIR` defaulting to `<repo>/target`.
   Both crates currently carry standalone `[workspace]` tables, so no
   `--locked`/`-p` flag is passed; Compass adds root workspace membership and
   converts them to workspace inheritance after merge (then `--locked -p` may
   be used by a follow-up).
3. Optionally builds `x86_64-apple-ios` and `lipo -create`s a fat simulator
   library when that target and `lipo` are present; otherwise uses the arm64
   simulator slice only.
4. Runs `xcodebuild -create-xcframework` with the hand-written header from
   `crates/lumina-ios-bridge/include` and writes
   `ios/Frameworks/LuminaIOSBridge.xcframework` (replacing any previous
   output; generated output is not committed).

`cargo build --manifest-path crates/lumina-ios-bridge/Cargo.toml --release`
on a Linux host produces the host `liblumina_ios_bridge.a` used only to verify
compilation and exported symbol names; it is **not** an iOS device/simulator
artifact and no iOS cross-compile has been run here.

## Signing and TestFlight drafts (owner-gated, OFF by default)

No certificates, provisioning profiles, API keys or other secrets are stored
in the repository. The signed archive job is gated by repository variables
(`IOS_CI_ENABLED == 'true'` and `IOS_SIGNING_ENABLED == 'true'` on a `v*` tag)
and is skipped by default.

Required GitHub Actions secrets when the owner enables signing (names only):

| Secret | Purpose |
| :--- | :--- |
| `IOS_CERT_P12_BASE64` | base64 Apple Distribution `.p12` |
| `IOS_CERT_PASSWORD` | password for the `.p12` |
| `IOS_PROVISIONING_PROFILE_BASE64` | base64 `.mobileprovision` for `io.github.ethanffu.luminaplayer` |
| `IOS_TEAM_ID` | Apple Developer Team ID |

`import-signing.sh` requires macOS (`security`, `xcodebuild`, `plutil`,
`base64`, `openssl`), rejects missing/placeholder variables, decodes secrets
into a private temporary directory without printing values, imports the
certificate into a temporary keychain under `$RUNNER_TEMP`, installs the
profile in `~/Library/MobileDevice/Provisioning Profiles/` and exports
`IOS_SIGNING_KEYCHAIN`/`IOS_PROVISIONING_PROFILE_UUID` to `$GITHUB_ENV`.
It is a draft and has not been executed on macOS.

`ExportOptions.plist` is a valid template with `method = app-store-connect`,
`destination = upload`, `signingStyle = automatic`,
`manageAppVersionAndBuildNumber = false` and a `YOUR_TEAM_ID` placeholder.
The gated workflow renders a temporary copy with `teamID` from `IOS_TEAM_ID`
before `xcodebuild -exportArchive`; never commit a rendered file. Upload via
Transporter/App Store Connect API key is intentionally not wired in P0 and
requires explicit owner approval plus API key secrets.

Owner prerequisites for activating signing/TestFlight (see `docs/IOS.md`):
Apple Developer Program enrollment, Team ID, App Store Connect app record with
bundle id `io.github.ethanffu.luminaplayer`, Distribution certificate/profile
or App Store Connect API key, and a physical device or TestFlight tester for
validation.

## Activation gates

1. Default: nothing runs — `release-ios.yml` has no `pull_request` trigger and
   both jobs are behind `vars.IOS_CI_ENABLED == 'true'`; the archive job also
   requires a `v*` tag and `vars.IOS_SIGNING_ENABLED == 'true'`.
2. Unsigned simulator CI: Beacon adds the shared PR `ios-simulator` job to
   `.github/workflows/ci.yml`/`cross-platform.yml` (Beacon-owned) or owner/Helm
   approves enabling `IOS_CI_ENABLED` for manual/tag runs of this draft. All
   `xcodebuild` steps/simulator device names remain UNVERIFIED until run on a
   real `macos-15` runner with Xcode 16+.
3. Signed archive: after owner prerequisites and secrets exist, set
   `IOS_SIGNING_ENABLED=true` on a `v*` tag (and extend with owner-approved
   upload). Until then no signing, archive export or TestFlight upload runs.

## Local Linux validation

- `bash -n packaging/ios/*.sh`
- `python3` + `plistlib` parse of `ExportOptions.plist` (placeholder token
  present, `app-store-connect`, `manageAppVersionAndBuildNumber` false).
- Rust host tests and staticlib build for both crates (see `docs/IOS.md`).
- macOS-only and unverified: xcframework assembly, `rustc` iOS cross-compile,
  `import-signing.sh`, keychain/profile handling, `xcodebuild archive`/
  `-exportArchive`, App Store Connect processing.
