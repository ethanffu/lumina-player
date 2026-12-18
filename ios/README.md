# Lumina Player iOS/iPadOS app shell

Status: P0 skeleton on Linux. **All Swift, Xcode, Simulator, AVFoundation and
signing steps are UNVERIFIED** because this host has no `swift`, `swiftc`,
`xcodebuild` or Apple SDKs. Only file structure, plists, JSON asset catalogs
and the pure-Rust contract/bridge crates (`cargo fmt`/`clippy`/`test`) are
verified locally. See [`docs/IOS.md`](../docs/IOS.md) for architecture,
capability matrix, validation evidence and ownership boundaries.

## Layout

```text
ios/
├── LuminaPlayer.xcodeproj/          # ONE universal iPhone+iPad app target
│   ├── project.pbxproj              # hand-authored, objectVersion 56
│   └── xcshareddata/xcschemes/LuminaPlayer.xcscheme
├── LuminaPlayer/                    # SwiftUI shell sources + Info.plist
│   ├── LuminaPlayerApp.swift
│   ├── AppModel.swift
│   ├── ContentView.swift
│   ├── LibraryView.swift
│   ├── PlayerView.swift
│   ├── SettingsView.swift
│   ├── Bridge/LuminaBridgeClient.swift
│   ├── Info.plist
│   ├── PrivacyInfo.xcprivacy
│   └── Assets.xcassets/{Contents.json,AppIcon.appiconset,AccentColor.colorset}
├── LuminaCoreKit/                   # local Swift Package (pure Swift DTOs)
│   ├── Package.swift
│   ├── Sources/LuminaCoreKit/
│   └── Tests/LuminaCoreKitTests/
├── project.yml                      # XcodeGen regeneration aid (optional)
└── README.md
```

Key settings baked into the app target:

- `SDKROOT = iphoneos`, `SUPPORTED_PLATFORMS = "iphoneos iphonesimulator"`
- `IPHONEOS_DEPLOYMENT_TARGET = 18.0`, `TARGETED_DEVICE_FAMILY = "1,2"`
- `PRODUCT_BUNDLE_IDENTIFIER = io.github.ethanffu.luminaplayer`
- `SWIFT_VERSION = 5.0`, `MARKETING_VERSION = 0.1.0`,
  `CURRENT_PROJECT_VERSION = 1`
- `GENERATE_INFOPLIST_FILE = NO`, `INFOPLIST_FILE = LuminaPlayer/Info.plist`
- `CODE_SIGN_STYLE = Automatic`, `DEVELOPMENT_TEAM = ""` (unsigned/blank by
  default; simulator builds pass `CODE_SIGNING_ALLOWED=NO`)
- Local package reference `LuminaCoreKit` (`relativePath = LuminaCoreKit`,
  resolved from the `.xcodeproj` directory `ios/`).

The Xcode project and the local Swift package DTOs are hand-maintained for P0.
`ios/project.yml` is a documentation/regeneration aid only; the committed
`.xcodeproj` is the source of truth so `xcodebuild -project ...` works without
XcodeGen. If regenerating on macOS, review the pbxproj/scheme diff because
XcodeGen may change `objectVersion` and scheme test wiring.

## Building and testing on macOS (UNVERIFIED here)

```bash
# 1. Rust contract and bridge tests (also run on Linux)
cargo test --manifest-path crates/lumina-backend-ios/Cargo.toml
cargo test --manifest-path crates/lumina-ios-bridge/Cargo.toml

# 2. Assemble the Rust static library as an xcframework
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
packaging/ios/build-rust-xcframework.sh
# -> ios/Frameworks/LuminaIOSBridge.xcframework
#    (generated output; not committed)

# 3. Simulator build without signing
xcodebuild -project ios/LuminaPlayer.xcodeproj -scheme LuminaPlayer \
  -configuration Debug -sdk iphonesimulator \
  -destination 'generic/platform=iOS Simulator' \
  CODE_SIGNING_ALLOWED=NO build

# 4. Simulator tests (device name is a placeholder; adjust to installed Xcode)
xcodebuild -project ios/LuminaPlayer.xcodeproj -scheme LuminaPlayer \
  -destination 'platform=iOS Simulator,name=iPhone 16' \
  CODE_SIGNING_ALLOWED=NO test

# 5. Or open in Xcode 16+ and run the LuminaPlayer scheme / package tests
open ios/LuminaPlayer.xcodeproj
```

The P0 app target links only the local `LuminaCoreKit` package. It does not yet
link the Rust static library or call the C ABI: `Bridge/LuminaBridgeClient.swift`
contains `PlaceholderBridgeClient` with a `canImport(LuminaIOSBridge)` note.
C3 wires `ios/Frameworks/LuminaIOSBridge.xcframework` and the C header
`crates/lumina-ios-bridge/include/lumina_ios_bridge.h` into the app target and
replaces the placeholder. Until then, Settings shows a bridge placeholder
status and feature flags from the real capability JSON once linked.

## Icons and assets

No binary icon files are committed in P0, matching the repository policy in
`assets/macos/README.md`: `Assets.xcassets/AppIcon.appiconset/Contents.json` is a
valid single 1024x1024 universal iOS entry without an image filename. Future
source artwork is the Compass-owned `assets/icons/lumina-player.svg`; rasterized
copies belong under Sextant-owned `assets/ios/**` (not created in this item) and
must be reviewed before release. Do not invent placeholder binaries.

## Related files

- [`docs/IOS.md`](../docs/IOS.md) — platform doc, capability matrix, roadmap,
  verification ceiling and owner prerequisites.
- [`packaging/ios/README.md`](../packaging/ios/README.md) — xcframework build,
  signing drafts and activation gates.
- [`crates/lumina-backend-ios`](../crates/lumina-backend-ios) — pure-Rust
  AVFoundation contract, op/event/capability DTOs, degraded command policy.
- [`crates/lumina-ios-bridge`](../crates/lumina-ios-bridge) — C ABI JSON
  static library and `include/lumina_ios_bridge.h`.
- [`.github/workflows/release-ios.yml`](../.github/workflows/release-ios.yml) —
  draft gated workflow (signing off by default; no PR trigger).
