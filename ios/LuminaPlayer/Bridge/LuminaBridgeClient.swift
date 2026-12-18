import Foundation
import LuminaCoreKit

// C-ABI backed bridge client. The C functions are declared in
// crates/lumina-ios-bridge/include/lumina_ios_bridge.h and imported through
// ios/LuminaPlayer/LuminaPlayer-Bridging-Header.h; the static library is built
// by the Xcode run-script build phase (ios/scripts/build-rust-bridge.sh).
//
// Threading: all entry points are serialized by one process-wide Rust mutex,
// and the Swift app calls them on the main thread (AppModel/host timer) so
// op/event ordering matches AVFoundation callbacks.

typealias LuminaBridgeClient = CABridgeClient

enum BridgeClientError: Error, LocalizedError {
    case emptyResponse(call: String)
    case bridge(String)
    case decoding(call: String, detail: String)
    case encoding(String)

    var errorDescription: String? {
        switch self {
        case .emptyResponse(let call):
            return "\(call) returned no response from the Rust bridge."
        case .bridge(let message):
            return message
        case .decoding(let call, let detail):
            return "\(call) returned invalid JSON: \(detail)"
        case .encoding(let detail):
            return "Failed to encode bridge request: \(detail)"
        }
    }
}

private struct BridgeErrorEnvelope: Decodable {
    let error: String
    let errorCode: String?
}

private struct BridgeInitOptions: Encodable {
    let config_dir: String
    let data_dir: String
    let cache_dir: String
    let temp_dir: String
}

private struct BridgeOkResponse: Decodable {
    let ok: Bool
}

private func bridgeStaticVersion() -> String {
    guard let pointer = lumina_ios_bridge_version() else {
        return "unknown"
    }
    return String(cString: pointer)
}

private func consumeBridgeString(_ pointer: UnsafeMutablePointer<CChar>?) -> String? {
    guard let pointer else {
        return nil
    }
    defer { lumina_ios_free_string(pointer) }
    return String(cString: pointer)
}

private func decodeBridgeResponse<T: Decodable>(
    _ type: T.Type,
    raw: String?,
    call: String
) throws -> T {
    guard let raw else {
        throw BridgeClientError.emptyResponse(call: call)
    }
    let data = Data(raw.utf8)
    if let envelope = try? JSONDecoder().decode(BridgeErrorEnvelope.self, from: data) {
        throw BridgeClientError.bridge(envelope.error)
    }
    do {
        return try JSONDecoder().decode(type, from: data)
    } catch {
        throw BridgeClientError.decoding(call: call, detail: "\(error)")
    }
}

final class CABridgeClient: BridgeClient, @unchecked Sendable {
    /// Non-nil when the sandbox directory initialization failed with anything
    /// other than an already-initialized singleton.
    let initializationError: String?
    let initResponse: BridgeInitResponse?

    private let versionText: String
    private let coreVersionText: String

    init() {
        let fm = FileManager.default
        let appSupport = (try? fm.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )) ?? fm.temporaryDirectory
        let caches = (try? fm.url(
            for: .cachesDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        )) ?? fm.temporaryDirectory
        let base = appSupport.appendingPathComponent("LuminaPlayer", isDirectory: true)
        let configDir = base.appendingPathComponent("Config", isDirectory: true)
        let dataDir = base.appendingPathComponent("Data", isDirectory: true)
        let cacheDir = caches.appendingPathComponent("LuminaPlayer", isDirectory: true)
        let tempDir = fm.temporaryDirectory.appendingPathComponent("LuminaPlayer", isDirectory: true)

        let options = BridgeInitOptions(
            config_dir: configDir.path,
            data_dir: dataDir.path,
            cache_dir: cacheDir.path,
            temp_dir: tempDir.path
        )
        let raw: String?
        do {
            let data = try JSONEncoder().encode(options)
            let json = String(data: data, encoding: .utf8) ?? "{}"
            raw = json.withCString { ptr in
                consumeBridgeString(lumina_ios_init(ptr))
            }
        } catch {
            raw = nil
        }

        var response: BridgeInitResponse?
        var errorText: String?
        if let raw {
            do {
                response = try decodeBridgeResponse(
                    BridgeInitResponse.self,
                    raw: raw,
                    call: "lumina_ios_init"
                )
            } catch {
                let message = (error as? LocalizedError)?.errorDescription ?? "\(error)"
                if !message.contains("already_initialized") {
                    errorText = message
                }
            }
        } else {
            errorText = "Failed to encode lumina_ios_init options"
        }

        self.initResponse = response
        self.initializationError = errorText
        self.versionText = response?.bridgeVersion ?? bridgeStaticVersion()
        self.coreVersionText = response?.coreVersion ?? ""
    }

    func bridgeVersion() -> String {
        versionText
    }

    func coreVersion() -> String {
        coreVersionText
    }

    func capabilities() throws -> BridgeCapabilities {
        let raw = consumeBridgeString(lumina_ios_capabilities())
        return try decodeBridgeResponse(
            BridgeCapabilities.self,
            raw: raw,
            call: "lumina_ios_capabilities"
        )
    }

    func snapshot() throws -> BridgeSnapshot {
        let raw = consumeBridgeString(lumina_ios_snapshot())
        return try decodeBridgeResponse(
            BridgeSnapshot.self,
            raw: raw,
            call: "lumina_ios_snapshot"
        )
    }

    func dispatch(_ action: BridgeAction) throws -> BridgeEventsResponse {
        let data: Data
        do {
            data = try JSONEncoder().encode(action)
        } catch {
            throw BridgeClientError.encoding("\(error)")
        }
        guard let json = String(data: data, encoding: .utf8) else {
            throw BridgeClientError.encoding("unable to create UTF-8 action JSON")
        }
        let raw = json.withCString { ptr in
            consumeBridgeString(lumina_ios_dispatch(ptr))
        }
        return try decodeBridgeResponse(
            BridgeEventsResponse.self,
            raw: raw,
            call: "lumina_ios_dispatch"
        )
    }

    func pollEvents() throws -> BridgeEventsResponse {
        let raw = consumeBridgeString(lumina_ios_poll_events())
        return try decodeBridgeResponse(
            BridgeEventsResponse.self,
            raw: raw,
            call: "lumina_ios_poll_events"
        )
    }

    func pollOps() throws -> [BridgeOp] {
        let raw = consumeBridgeString(lumina_ios_poll_ops())
        return try decodeBridgeResponse(
            [BridgeOp].self,
            raw: raw,
            call: "lumina_ios_poll_ops"
        )
    }

    func onHostEvent(_ eventJSON: String) throws -> BridgeEventsResponse {
        let raw = eventJSON.withCString { ptr in
            consumeBridgeString(lumina_ios_on_host_event(ptr))
        }
        return try decodeBridgeResponse(
            BridgeEventsResponse.self,
            raw: raw,
            call: "lumina_ios_on_host_event"
        )
    }

    func shutdown() throws {
        let raw = consumeBridgeString(lumina_ios_shutdown())
        _ = try decodeBridgeResponse(
            BridgeOkResponse.self,
            raw: raw,
            call: "lumina_ios_shutdown"
        )
    }
}
