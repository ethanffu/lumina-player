import Foundation
import Observation
import LuminaCoreKit

enum AppSection: String, CaseIterable, Identifiable, Hashable {
    case library
    case player
    case settings

    var id: String { rawValue }

    var title: String {
        switch self {
        case .library:
            return "Library"
        case .player:
            return "Now Playing"
        case .settings:
            return "Settings"
        }
    }

    var systemImage: String {
        switch self {
        case .library:
            return "music.note.list"
        case .player:
            return "play.circle"
        case .settings:
            return "gear"
        }
    }
}

struct LibraryItem: Identifiable, Hashable {
    let id = UUID()
    let title: String
    let subtitle: String
}

@Observable
final class AppModel {
    var selectedSection: AppSection = .library
    var libraryItems: [LibraryItem] = []
    var capabilities: BridgeCapabilities?
    var bridgeStatusText: String = "Bridge not initialized"
    var isPlaying: Bool = false
    var position: Double = 0.0

    private let bridge: any BridgeClient

    init(bridge: any BridgeClient = PlaceholderBridgeClient()) {
        self.bridge = bridge
        let version = bridge.bridgeVersion()
        if let loaded = try? bridge.capabilities() {
            self.capabilities = loaded
            self.bridgeStatusText = "Bridge \(version) linked"
        } else {
            self.capabilities = nil
            self.bridgeStatusText = "Bridge \(version) placeholder (C3 wires the static library)"
        }
    }

    func select(_ section: AppSection) {
        selectedSection = section
    }

    func togglePlayback() {
        isPlaying.toggle()
    }
}
