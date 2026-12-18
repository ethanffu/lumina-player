# iOS/iPadOS packaging

Status: P1 implementation draft (unsigned by default). Everything that runs
`xcodebuild`, `rustc --target *-apple-ios*`, `lipo` or Apple signing is
**UNVERIFIED** on the Linux work host. Only `bash -n`, plist/JSON parsing and
Rust host tests are verified locally; the unsigned simulator compile/link runs
in the shared `ios-simulator` macOS CI job. See [`docs/IOS.md`](../../docs/IOS.md)
for architecture, capability matrix, T4 alignment status and owner
prerequisites.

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
  (`liblumina_ios_bridge.a`) and `include/lumina_ios_bridge.h`; workspace member
  via Compass PR #86.
- `crates/lumina-backend-ios/**` — pure-Rust AVFoundation contract and
  `PlaybackCapabilities` projection; workspace member.
- `ios/**` — universal Xcode app target, SwiftUI P1 player, AVPlayer host and
  local `LuminaCoreKit` Swift package.
- `ios/scripts/build-rust-bridge.sh` — Xcode Run Script build phase that builds
  the Rust static library for the active SDK/architecture and writes
  `ios/Frameworks/liblumina_ios_bridge.a` (gitignored).
- `.github/workflows/cross-platform.yml` — shared Beacon-owned `ios-simulator`
  job (PR #88) on `macos-15`.
- `.github/workflows/release-ios.yml` — draft workflow gated off by default.

## Unsigned simulator CI (`ios-simulator`, shared CI)

Beacon added the shared PR job `ios-simulator` (`iOS simulator build check`) to
`.github/workflows/cross-platform.yml` in PR #88. It runs on `macos-15`:

1. `cargo fmt --all -- --check`
2. `cargo clippy -p lumina-backend-ios -p lumina-ios-bridge --all-targets --locked -- -D warnings`
3. `cargo test -p lumina-backend-ios -p lumina-ios-bridge --locked`
4. Unsigned simulator build:
   `xcodebuild -project ios/LuminaPlayer.xcodeproj -scheme LuminaPlayer -configuration Debug -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build`

The Xcode target's `Build Rust Bridge` run-script phase builds
`lumina-ios-bridge` via `ios/scripts/build-rust-bridge.sh` (using
`cargo build --locked -p lumina-ios-bridge --lib --release --target <triple>`,
installing missing Rust targets with `rustup target add` and lipo-ing simulator
slices when multiple `ARCHS` are requested). Swift imports the C header through
`LuminaPlayer-Bridging-Header.h` with
`HEADER_SEARCH_PATHS = $(SRCROOT)/../crates/lumina-ios-bridge/include` and links
`ios/Frameworks/liblumina_ios_bridge.a` via `LIBRARY_SEARCH_PATHS` /
`OTHER_LDFLAGS`. The app build does not require a prebuilt xcframework.

Swift runtime behavior and tests remain **UNVERIFIED** by the shared job: it
compiles and links the app target for the simulator but does not boot a
simulator, run `LuminaCoreKit` XCTest cases or exercise AVFoundation playback.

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
2. Builds workspace member `lumina-ios-bridge` as a release static library via
   `cargo build --manifest-path <repo>/Cargo.toml --locked -p lumina-ios-bridge
   --release --lib --target <triple>` with `CARGO_TARGET_DIR` defaulting to
   `<repo>/target`. Both iOS crates are root workspace members (PR #86), so
   `--locked -p` matches the root workspace build.
3. Optionally builds `x86_64-apple-ios` and `lipo -create`s a fat simulator
   library when that target and `lipo` are present; otherwise uses the arm64
   simulator slice only.
4. Runs `xcodebuild -create-xcframework` with the hand-written header from
   `crates/lumina-ios-bridge/include` and writes
   `ios/Frameworks/LuminaIOSBridge.xcframework` (replacing any previous
   output; generated output is not committed).

`cargo build -p lumina-ios-bridge --release` on a Linux host produces the host
`liblumina_ios_bridge.a` used only to verify compilation and exported symbol
names; it is **not** an iOS device/simulator artifact and no iOS cross-compile
has been run locally. Cross-compilation and xcframework assembly are UNVERIFIED
until executed on macOS.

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
Transporter/App Store Connect API key is intentionally not wired and requires
explicit owner approval plus API key secrets.

Owner prerequisites for activating signing/TestFlight (see `docs/IOS.md`):
Apple Developer Program enrollment, Team ID, App Store Connect app record with
bundle id `io.github.ethanffu.luminaplayer`, Distribution certificate/profile
or App Store Connect API key, and a physical device or TestFlight tester for
validation.

## Activation gates

1. Default: the draft `release-ios.yml` workflow has no `pull_request` trigger
   and both jobs are behind `vars.IOS_CI_ENABLED == 'true'`; the archive job
   also requires a `v*` tag and `vars.IOS_SIGNING_ENABLED == 'true'`.
2. Unsigned simulator PR CI: the shared `ios-simulator` job in
   `.github/workflows/cross-platform.yml` is active for every PR (Beacon-owned;
   it runs the Rust host checks and unsigned `xcodebuild` simulator build). It
   does not sign, archive, run simulator tests or upload artifacts.
3. Signed archive: after owner prerequisites and secrets exist, set
   `IOS_SIGNING_ENABLED=true` on a `v*` tag (and extend with owner-approved
   upload). Until then no signing, archive export or TestFlight upload runs.

## Local Linux validation

- `bash -n packaging/ios/*.sh ios/scripts/*.sh`
- `python3` + `plistlib` parse of `ExportOptions.plist`, `Info.plist`,
  `PrivacyInfo.xcprivacy`; JSON parse of asset catalogs.
- Rust host tests/clippy for both crates (see `docs/IOS.md`); pbxproj structural
  checks (braces, unique IDs, path refs exist, new Swift files in Sources).
- macOS-only and unverified: Xcode/Swift compile/link, AVFoundation runtime,
  xcframework assembly, `rustc` iOS cross-compile, `import-signing.sh`,
  keychain/profile handling, `xcodebuild archive`/`-exportArchive`, App Store
  Connect/TestFlight processing.
