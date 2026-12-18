import Foundation
import LuminaCoreKit

// P0 shell boundary: the app links only LuminaCoreKit (pure Swift DTOs) so
// the Xcode project builds before the Rust xcframework exists. C3 replaces
// PlaceholderBridgeClient with a C-ABI backed client linked against
// ios/Frameworks/LuminaIOSBridge.xcframework and the functions declared in
// crates/lumina-ios-bridge/include/lumina_ios_bridge.h:
//
// #if canImport(LuminaIOSBridge)
// import LuminaIOSBridge
// // call lumina_ios_init / dispatch / poll_ops / on_host_event / free_string
// #else
// placeholder below
// #endif
//
// The static library symbols are plain C functions; section 3 of docs/IOS.md
// documents the sandbox-directory init contract and JSON envelopes.

enum PlaceholderBridgeError: Error, LocalizedError {
    case notLinked

    var errorDescription: String? {
        switch self {
        case .notLinked:
            return "P0 placeholder: the Rust static library is not linked yet (see docs/IOS.md, C3)."
        }
    }
}

final class PlaceholderBridgeClient: BridgeClient {
    func bridgeVersion() -> String {
        "0.1.0"
    }

    func capabilities() throws -> BridgeCapabilities {
        throw PlaceholderBridgeError.notLinked
    }

    func snapshot() throws -> BridgeSnapshot {
        throw PlaceholderBridgeError.notLinked
    }

    func dispatch(_ action: BridgeAction) throws -> BridgeEventsResponse {
        throw PlaceholderBridgeError.notLinked
    }

    func pollEvents() throws -> BridgeEventsResponse {
        throw PlaceholderBridgeError.notLinked
    }

    func pollOps() throws -> [BridgeOp] {
        []
    }

    func onHostEvent(_ eventJSON: String) throws -> BridgeEventsResponse {
        throw PlaceholderBridgeError.notLinked
    }
}
