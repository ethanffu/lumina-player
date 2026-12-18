// swift-tools-version: 6.0
import PackageDescription

// The package requires Swift 6 tooling (Xcode 16+, matching iOS 18 SDK), while
// its targets stay in Swift 5 language mode to match the app target's
// SWIFT_VERSION = 5.0 setting. UNVERIFIED: no Swift toolchain on the Linux host.
let package = Package(
    name: "LuminaCoreKit",
    platforms: [
        .iOS(.v18)
    ],
    products: [
        .library(
            name: "LuminaCoreKit",
            targets: ["LuminaCoreKit"]
        )
    ],
    targets: [
        .target(
            name: "LuminaCoreKit",
            path: "Sources/LuminaCoreKit",
            swiftSettings: [
                .swiftLanguageMode(.v5)
            ]
        ),
        .testTarget(
            name: "LuminaCoreKitTests",
            dependencies: ["LuminaCoreKit"],
            path: "Tests/LuminaCoreKitTests",
            swiftSettings: [
                .swiftLanguageMode(.v5)
            ]
        )
    ]
)
