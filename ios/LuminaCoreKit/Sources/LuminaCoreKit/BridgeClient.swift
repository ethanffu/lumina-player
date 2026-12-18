import Foundation

/// Async-free client boundary between the SwiftUI app and the Rust C ABI
/// library.
///
/// P0 ships only a placeholder implementation in the app target; C3 links
/// `lumina_ios_*` from `ios/Frameworks/LuminaIOSBridge.xcframework` and
/// decodes the JSON envelopes defined in `crates/lumina-backend-ios` /
/// `crates/lumina-ios-bridge`.
public protocol BridgeClient: Sendable {
    func bridgeVersion() -> String
    func capabilities() throws -> BridgeCapabilities
    func snapshot() throws -> BridgeSnapshot
    func dispatch(_ action: BridgeAction) throws -> BridgeEventsResponse
    func pollEvents() throws -> BridgeEventsResponse
    func pollOps() throws -> [BridgeOp]
    func onHostEvent(_ eventJSON: String) throws -> BridgeEventsResponse
}
