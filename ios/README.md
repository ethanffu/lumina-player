# Lumina Player iOS/iPadOS app

Status: P1 basic playback loop. This work host is Linux with **no** `swift`,
`swiftc`, `xcodebuild` or Apple SDKs, so Swift/Xcode/AVFoundation runtime and
Swift tests are **UNVERIFIED** locally; the shared macOS `ios-simulator` CI job
compiles and links the app + Rust static library unsigned. See
[`docs/IOS.md`](../docs/IOS.md) for architecture, capability matrix, T4
alignment status, validation evidence and ownership boundaries.

## Layout

```text
ios/
├── LuminaPlayer.xcodeproj/          # ONE universal iPhone+iPad app target
│   ├── project.pbxproj              # objectVersion 56, Rust build phase
│   └── xcshareddata/xcschemes/LuminaPlayer.xcscheme
├── LuminaPlayer/                    # SwiftUI P1 app sources + Info.plist
│   ├── LuminaPlayerApp.swift
│   ├── AppModel.swift               # bridge polling, settings, queue, actions
│   ├── ContentView.swift            # adaptive split/compact navigation
│   ├── LibraryView.swift            # fileImporter, URL sheet, queue list
│   ├── PlayerView.swift             # player UI + full-screen cover
│   ├── MiniPlayerView.swift         # persistent compact mini player bar
│   ├── SettingsView.swift           # settings persistence, capabilities, About
│   ├── Bridge/LuminaBridgeClient.swift  # C-ABI backed client
│   ├── Player/AVPlayerHost.swift    # AVPlayer op execution + host events
│   ├── Player/AudioSessionController.swift   # AVAudioSession background audio
│   ├── Player/MediaSessionController.swift   # Now Playing + remote commands
│   ├── Player/PictureInPictureController.swift # AVKit PiP over AVPlayerLayer
│   ├── Player/PlayerSurfaceView.swift
│   ├── LuminaPlayer-Bridging-Header.h
│   ├── Info.plist
│   ├── PrivacyInfo.xcprivacy
│   └── Assets.xcassets/{Contents.json,AppIcon.appiconset,AccentColor.colorset}
├── LuminaCoreKit/                   # local Swift Package (DTOs + gating)
│   ├── Package.swift
│   ├── Sources/LuminaCoreKit/
│   └── Tests/LuminaCoreKitTests/
├── scripts/build-rust-bridge.sh     # Xcode Run Script -> ios/Frameworks
├── project.yml                      # XcodeGen regeneration aid (optional)
└── README.md
```

Key app target settings:

- `SDKROOT = iphoneos`, `SUPPORTED_PLATFORMS = "iphoneos iphonesimulator"`,
  `IPHONEOS_DEPLOYMENT_TARGET = 18.0`, `TARGETED_DEVICE_FAMILY = "1,2"`
- `PRODUCT_BUNDLE_IDENTIFIER = io.github.ethanffu.luminaplayer`
- `SWIFT_VERSION = 5.0`, `MARKETING_VERSION = 0.1.0`,
  `CURRENT_PROJECT_VERSION = 1`
- `GENERATE_INFOPLIST_FILE = NO`, `INFOPLIST_FILE = LuminaPlayer/Info.plist`
- `CODE_SIGN_STYLE = Automatic`, `DEVELOPMENT_TEAM = ""`
- `SWIFT_OBJC_BRIDGING_HEADER = $(SRCROOT)/LuminaPlayer/LuminaPlayer-Bridging-Header.h`
- `HEADER_SEARCH_PATHS` includes `$(SRCROOT)/../crates/lumina-ios-bridge/include`
- `LIBRARY_SEARCH_PATHS` includes `$(SRCROOT)/Frameworks`;
  `OTHER_LDFLAGS` links `-llumina_ios_bridge` plus Security/CoreFoundation/
  SystemConfiguration
- `ENABLE_USER_SCRIPT_SANDBOXING = NO`; pre-build phase `Build Rust Bridge`
  runs `/bin/bash "$SRCROOT/scripts/build-rust-bridge.sh"` to build
  `liblumina_ios_bridge.a` for the active SDK/architecture(s) into
  `ios/Frameworks/` (generated, gitignored).
- Local package reference `LuminaCoreKit` (`relativePath = LuminaCoreKit`).

## P1 behavior

- `CABridgeClient` initializes the Rust singleton with sandbox
  Application Support/Caches/tmp directories (`LuminaPlayer` subfolders) and
  calls `lumina_ios_capabilities`/`snapshot`/`dispatch`/`poll_ops`/
  `poll_events`/`on_host_event`, freeing every returned string.
- Library screen: `.fileImporter` for local media, direct http(s)/HLS URL entry
  with validation, queue list (tap to play, swipe delete, clear), and
  open/enqueue menu actions. Security-scoped URLs are retained for the session.
- Player screen: `AVPlayerLayer` surface, play/pause/toggle, stop, ±10 s skip,
  next/previous, scrubber with live position/duration (no fighting while
  dragging), volume 0–100% (capability-clamped, no >100 boost), mute, speed menu
  constrained by supported range, embedded audio/subtitle track pickers backed
  by `AVMediaSelectionGroup` (gated by capabilities), error/loading/buffering
  indicators and full-screen playback with adaptive layout.
- Settings: persisted default volume, default speed, autoplay on open and queue/
  repeat mode via `UserDefaults`, bridge status, generic capability summary
  (features, volume/speed range, hwdec modes), platform feature flags and About.
- `AVPlayerHost` executes Rust-queued ops and reports `prepared`, `state`,
  `position`, `buffering`, `completed`, `error`, `warning`, `tracks`,
  `screenshot_failed` and `command_result` host events. Chapters/screenshot/
  external subtitle/transform/adjustment ops are degraded warning/no-op in the
  P1 host and not exposed in P1 UI (C4); A-B loop is applied in the position
  observer. Runtime behavior is **UNVERIFIED**.

## Building and testing on macOS (UNVERIFIED locally)

The simplest path is Xcode (or the shared `ios-simulator` CI job), because the
app target's `Build Rust Bridge` run script invokes Cargo for the simulator
target (`rustup target add aarch64-apple-ios-sim` / `x86_64-apple-ios` happens
automatically when rustup is available).

```bash
# 1. Rust contract and bridge tests (also run on Linux)
cargo test -p lumina-backend-ios -p lumina-ios-bridge --locked

# 2. Optional prebuilt xcframework (not required by the app build script)
packaging/ios/build-rust-xcframework.sh

# 3. Simulator build without signing (same command as shared CI)
xcodebuild -project ios/LuminaPlayer.xcodeproj -scheme LuminaPlayer \
  -configuration Debug -sdk iphonesimulator \
  -destination 'generic/platform=iOS Simulator' \
  CODE_SIGNING_ALLOWED=NO build

# 4. Run on a simulator/device (UNVERIFIED)
open ios/LuminaPlayer.xcodeproj
# Swift package tests (not run by the shared simulator CI job):
xcodebuild test -scheme LuminaCoreKit -destination 'platform=iOS Simulator,name=iPhone 16'
```

`project.pbxproj` is hand-authored/structurally validated; `project.yml` is a
documentation/regeneration aid only — review any regenerated diff because
XcodeGen may change `objectVersion` and scheme wiring.

## Icons and assets

No binary icon files are committed, matching the repository policy in
`assets/macos/README.md`: `Assets.xcassets/AppIcon.appiconset/Contents.json` is a
valid single 1024x1024 universal iOS entry without an image filename. Future
source artwork is the Compass-owned `assets/icons/lumina-player.svg`; rasterized
copies belong under Sextant-owned `assets/ios/**` (not created yet) and must be
reviewed before release. Do not invent placeholder binaries.

## Related files

- [`docs/IOS.md`](../docs/IOS.md) — platform doc, capability matrix, T4 status,
  roadmap, verification ceiling and owner prerequisites.
- [`packaging/ios/README.md`](../packaging/ios/README.md) — xcframework build,
  shared CI job, signing drafts and activation gates.
- [`crates/lumina-backend-ios`](../crates/lumina-backend-ios) — pure-Rust
  AVFoundation contract, `PlaybackCapabilities` projection, track selection and
  degraded command policy.
- [`crates/lumina-ios-bridge`](../crates/lumina-ios-bridge) — C ABI JSON static
  library, `include/lumina_ios_bridge.h`, AppPaths init and `errorCode` mapping.
- [`.github/workflows/cross-platform.yml`](../.github/workflows/cross-platform.yml)
  — shared `ios-simulator` job (Beacon-owned).
- [`.github/workflows/release-ios.yml`](../.github/workflows/release-ios.yml) —
  draft gated workflow (signing off by default; no PR trigger).
