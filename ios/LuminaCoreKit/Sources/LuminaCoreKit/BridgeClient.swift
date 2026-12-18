import Foundation

/// Synchronous client boundary between the SwiftUI app and the Rust C ABI
/// library.
///
/// The app target's `CABridgeClient` calls the `lumina_ios_*` functions
/// declared in `crates/lumina-ios-bridge/include/lumina_ios_bridge.h` (linked
/// through the Xcode Rust build phase) and decodes the JSON envelopes defined
/// in `crates/lumina-backend-ios` / `crates/lumina-ios-bridge`.
public protocol BridgeClient: Sendable {
    func bridgeVersion() -> String
    func capabilities() throws -> BridgeCapabilities
    func snapshot() throws -> BridgeSnapshot
    func dispatch(_ action: BridgeAction) throws -> BridgeEventsResponse
    func pollEvents() throws -> BridgeEventsResponse
    func pollOps() throws -> [BridgeOp]
    func onHostEvent(_ eventJSON: String) throws -> BridgeEventsResponse
}
