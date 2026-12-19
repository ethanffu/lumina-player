import Foundation

/// Logical modifier flags for shortcut declarations (converted to UIKit
/// `UIKeyModifierFlags` by the iOS app target).
public struct ShortcutModifiers: OptionSet, Codable, Hashable, Sendable {
    public let rawValue: Int

    public init(rawValue: Int) {
        self.rawValue = rawValue
    }

    public static let shift = ShortcutModifiers(rawValue: 1 << 0)
    public static let command = ShortcutModifiers(rawValue: 1 << 1)
    public static let option = ShortcutModifiers(rawValue: 1 << 2)
    public static let control = ShortcutModifiers(rawValue: 1 << 3)

    public static let none: ShortcutModifiers = []
}

/// Core playback/navigation actions reachable from hardware keyboard and
/// pointer shortcuts. All actions route through AppModel/BridgeAction.
public enum ShortcutAction: String, CaseIterable, Codable, Hashable, Sendable {
    case togglePlayPause
    case seekBackward10
    case seekForward10
    case seekBackward30
    case seekForward30
    case volumeUp
    case volumeDown
    case toggleMute
    case toggleFullscreen
    case exitFullscreenOrClose
    case speedDown
    case speedUp
    case speedReset
    case cycleSubtitle
    case cycleAudioTrack
    case nextItem
    case previousItem
    case toggleSubtitleVisibility
    case openSettings
    case navigateLibrary
    case navigatePlayer
    case navigateSettings

    /// Prism i18n catalog key id for this action's label.
    public var catalogKey: String {
        switch self {
        case .togglePlayPause: return "ActionPlayPause"
        case .seekBackward10: return "ShortcutActionSeekBackward10"
        case .seekForward10: return "ShortcutActionSeekForward10"
        case .seekBackward30: return "ActionSeekBackwardLarge"
        case .seekForward30: return "ActionSeekForwardLarge"
        case .volumeUp: return "ActionVolumeUp"
        case .volumeDown: return "ActionVolumeDown"
        case .toggleMute: return "ActionMute"
        case .toggleFullscreen: return "ActionFullscreen"
        case .exitFullscreenOrClose: return "ActionExitFullscreen"
        case .speedDown: return "ActionSpeedDown"
        case .speedUp: return "ActionSpeedUp"
        case .speedReset: return "ActionSpeedReset"
        case .cycleSubtitle: return "ActionCycleSubtitle"
        case .cycleAudioTrack: return "ActionCycleAudio"
        case .nextItem: return "ActionNext"
        case .previousItem: return "ActionPrevious"
        case .toggleSubtitleVisibility: return "ActionToggleSubVisibility"
        case .openSettings: return "ActionOpenSettings"
        case .navigateLibrary: return "Library"
        case .navigatePlayer: return "NowPlaying"
        case .navigateSettings: return "SettingsTitle"
        }
    }
}

/// One keyboard binding: logical key name + modifiers -> action.
public struct ShortcutBinding: Equatable, Hashable, Sendable {
    public let action: ShortcutAction
    /// Logical key name ("space", "left", "escape", "m", "[", ...).
    public let key: String
    public let modifiers: ShortcutModifiers

    public init(action: ShortcutAction, key: String, modifiers: ShortcutModifiers = []) {
        self.action = action
        self.key = key
        self.modifiers = modifiers
    }

    /// Human-readable key chord for Settings/shortcut lists.
    public var displayString: String {
        var prefix = ""
        if modifiers.contains(.control) { prefix += "⌃" }
        if modifiers.contains(.option) { prefix += "⌥" }
        if modifiers.contains(.shift) { prefix += "⇧" }
        if modifiers.contains(.command) { prefix += "⌘" }
        let glyph: String
        switch key {
        case "space": glyph = "Space"
        case "left": glyph = "←"
        case "right": glyph = "→"
        case "up": glyph = "↑"
        case "down": glyph = "↓"
        case "escape": glyph = "Esc"
        case "backspace": glyph = "⌫"
        case "return": glyph = "↩"
        default:
            glyph = key.count == 1 ? key.uppercased() : key.capitalized
        }
        return prefix + glyph
    }
}

/// Canonical shortcut mapping table shared by the UIKit `UIKeyCommand`
/// bridge, SwiftUI Commands menu and Settings shortcut list.
public enum ShortcutMapping {
    /// Bindings in display order. Space and K both map to play/pause; arrows
    /// seek ±10s (Shift ±30s), matching the iOS transport controls while
    /// staying close to the Linux KEYBINDINGS core actions.
    public static let bindings: [ShortcutBinding] = [
        ShortcutBinding(action: .togglePlayPause, key: "space"),
        ShortcutBinding(action: .togglePlayPause, key: "k"),
        ShortcutBinding(action: .seekBackward10, key: "left"),
        ShortcutBinding(action: .seekForward10, key: "right"),
        ShortcutBinding(action: .seekBackward30, key: "left", modifiers: [.shift]),
        ShortcutBinding(action: .seekForward30, key: "right", modifiers: [.shift]),
        ShortcutBinding(action: .volumeUp, key: "up"),
        ShortcutBinding(action: .volumeDown, key: "down"),
        ShortcutBinding(action: .toggleMute, key: "m"),
        ShortcutBinding(action: .toggleFullscreen, key: "f"),
        ShortcutBinding(action: .exitFullscreenOrClose, key: "escape"),
        ShortcutBinding(action: .cycleSubtitle, key: "v"),
        ShortcutBinding(action: .cycleAudioTrack, key: "a"),
        ShortcutBinding(action: .toggleSubtitleVisibility, key: "u"),
        ShortcutBinding(action: .speedDown, key: "["),
        ShortcutBinding(action: .speedUp, key: "]"),
        ShortcutBinding(action: .speedReset, key: "backspace"),
        ShortcutBinding(action: .nextItem, key: "n"),
        ShortcutBinding(action: .previousItem, key: "p"),
        ShortcutBinding(action: .openSettings, key: ",", modifiers: [.command]),
        ShortcutBinding(action: .navigateLibrary, key: "1", modifiers: [.command]),
        ShortcutBinding(action: .navigatePlayer, key: "2", modifiers: [.command]),
        ShortcutBinding(action: .navigateSettings, key: "3", modifiers: [.command]),
    ]

    /// Actions shown in Settings (deduplicated in bindings order).
    public static let displayActions: [ShortcutAction] = {
        var seen = Set<ShortcutAction>()
        var actions: [ShortcutAction] = []
        for binding in bindings where seen.insert(binding.action).inserted {
            actions.append(binding.action)
        }
        return actions
    }()

    /// Resolve a logical key + modifier combination to its action.
    public static func action(forKey key: String, modifiers: ShortcutModifiers = []) -> ShortcutAction? {
        let normalized = normalizeKey(key)
        return bindings.first { binding in
            binding.key == normalized && binding.modifiers == modifiers
        }?.action
    }

    /// Bindings for one action (for example Space and K for play/pause).
    public static func bindings(for action: ShortcutAction) -> [ShortcutBinding] {
        bindings.filter { $0.action == action }
    }

    /// Display string joining every binding for an action (e.g. "Space / K").
    public static func displayString(for action: ShortcutAction) -> String {
        bindings(for: action).map(\.displayString).joined(separator: " / ")
    }

    /// Normalize a raw key or UIKit input constant to a logical key name.
    public static func normalizeKey(_ raw: String) -> String {
        switch raw {
        case " ": return "space"
        case UIKeyLiteral.leftArrow: return "left"
        case UIKeyLiteral.rightArrow: return "right"
        case UIKeyLiteral.upArrow: return "up"
        case UIKeyLiteral.downArrow: return "down"
        case UIKeyLiteral.escape: return "escape"
        case "\u{8}", UIKeyLiteral.delete: return "backspace"
        default: return raw.lowercased()
        }
    }

    /// Map a logical key to the UIKit `UIKeyCommand` input string.
    public static func uiKeyInput(for logicalKey: String) -> String {
        switch logicalKey {
        case "space": return " "
        case "left": return UIKeyLiteral.leftArrow
        case "right": return UIKeyLiteral.rightArrow
        case "up": return UIKeyLiteral.upArrow
        case "down": return UIKeyLiteral.downArrow
        case "escape": return UIKeyLiteral.escape
        case "backspace": return UIKeyLiteral.delete
        default: return logicalKey
        }
    }
}

/// UIKit key input constants kept as plain strings in the shared package so
/// LuminaCoreKit stays UIKit-free and testable on any Swift platform.
private enum UIKeyLiteral {
    static let leftArrow = "\u{F702}"
    static let rightArrow = "\u{F703}"
    static let upArrow = "\u{F700}"
    static let downArrow = "\u{F701}"
    static let escape = "\u{1B}"
    static let delete = "\u{7F}"
}

