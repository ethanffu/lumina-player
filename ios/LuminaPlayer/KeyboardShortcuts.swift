import Foundation
import LuminaCoreKit
import SwiftUI
import UIKit

/// UIKit hardware-keyboard responder that translates `UIKeyCommand`s through
/// the shared `ShortcutMapping` table into `AppModel` actions.
final class ShortcutViewController: UIViewController {
    var onShortcut: ((ShortcutAction) -> Void)?

    override var canBecomeFirstResponder: Bool { true }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if !(UIResponder.currentFirstResponder() is UITextInput) {
            becomeFirstResponder()
        }
    }

    override var keyCommands: [UIKeyCommand]? {
        // Filter before command registration: while a text input is focused,
        // return no commands so typing/space/backspace/letters never leak to
        // playback shortcuts.
        if UIResponder.currentFirstResponder() is UITextInput {
            return []
        }
        return ShortcutMapping.bindings.map { binding in
            let command = UIKeyCommand(
                input: ShortcutMapping.uiKeyInput(for: binding.key),
                modifierFlags: uiModifierFlags(binding.modifiers),
                action: #selector(handleKeyCommand(_:))
            )
            // Only navigation/seek/escape/space need priority over system
            // behavior; printable letters/backspace yield more readily.
            if ["left", "right", "up", "down", "escape", "space"].contains(binding.key) {
                command.wantsPriorityOverSystemBehavior = true
            }
            return command
        }
    }

    @objc private func handleKeyCommand(_ command: UIKeyCommand) {
        // Never swallow keys while the user is typing in a text field (for
        // example the direct URL sheet).
        if UIResponder.currentFirstResponder() is UITextInput {
            return
        }
        let modifiers = shortcutModifiers(command.modifierFlags)
        guard let action = ShortcutMapping.action(
            forKey: ShortcutMapping.normalizeKey(command.input ?? ""),
            modifiers: modifiers
        ) else {
            return
        }
        onShortcut?(action)
    }

    private func uiModifierFlags(_ modifiers: ShortcutModifiers) -> UIKeyModifierFlags {
        var flags: UIKeyModifierFlags = []
        if modifiers.contains(.shift) { flags.insert(.shift) }
        if modifiers.contains(.command) { flags.insert(.command) }
        if modifiers.contains(.option) { flags.insert(.alternate) }
        if modifiers.contains(.control) { flags.insert(.control) }
        return flags
    }

    private func shortcutModifiers(_ flags: UIKeyModifierFlags) -> ShortcutModifiers {
        var modifiers: ShortcutModifiers = []
        if flags.contains(.shift) { modifiers.insert(.shift) }
        if flags.contains(.command) { modifiers.insert(.command) }
        if flags.contains(.alternate) { modifiers.insert(.option) }
        if flags.contains(.control) { modifiers.insert(.control) }
        return modifiers
    }
}

private final class FirstResponderTracker {
    static let shared = FirstResponderTracker()
    weak var responder: UIResponder?
}

private extension UIResponder {
    @objc func trackFirstResponder(_ sender: Any?) {
        FirstResponderTracker.shared.responder = self
    }

    static func currentFirstResponder() -> UIResponder? {
        FirstResponderTracker.shared.responder = nil
        UIApplication.shared.sendAction(
            #selector(UIResponder.trackFirstResponder(_:)),
            to: nil,
            from: nil,
            for: nil
        )
        return FirstResponderTracker.shared.responder
    }
}

/// Invisible responder attached to the root view so hardware keyboard
/// shortcuts work on iPad and iPhone without stealing text input.
struct ShortcutKeyBridge: UIViewControllerRepresentable {
    let model: AppModel

    func makeUIViewController(context: Context) -> ShortcutViewController {
        let controller = ShortcutViewController()
        controller.onShortcut = { [weak model] action in
            model?.handleShortcut(action)
        }
        return controller
    }

    func updateUIViewController(_ uiViewController: ShortcutViewController, context: Context) {}
}

extension View {
    /// Attach an isolated hardware-key responder to the current presentation
    /// (root, fullscreen cover or sheet). Each presentation controller needs
    /// its own responder chain participant for UIKeyCommand delivery.
    func shortcutKeyBridge(model: AppModel) -> some View {
        background(
            ShortcutKeyBridge(model: model)
                .frame(width: 1, height: 1)
                .allowsHitTesting(false)
        )
    }
}

/// SwiftUI Commands menu mirror of the shortcut table for iPadOS menu-bar
/// discoverability. Key handling itself lives in `ShortcutKeyBridge` so a
/// command is never fired twice.
struct ShortcutCommands: Commands {
    let model: AppModel

    var body: some Commands {
        CommandMenu(Text(model.t("P2KeyboardShortcuts"))) {
            Button(model.t("ActionPlayPause")) { model.handleShortcut(.togglePlayPause) }
            Button(model.t("ShortcutActionSeekBackward10")) { model.handleShortcut(.seekBackward10) }
            Button(model.t("ShortcutActionSeekForward10")) { model.handleShortcut(.seekForward10) }
            Button(model.t("ActionSeekBackwardLarge")) { model.handleShortcut(.seekBackward30) }
            Button(model.t("ActionSeekForwardLarge")) { model.handleShortcut(.seekForward30) }
            Divider()
            Button(model.t("ActionVolumeUp")) { model.handleShortcut(.volumeUp) }
            Button(model.t("ActionVolumeDown")) { model.handleShortcut(.volumeDown) }
            Button(model.t("ActionMute")) { model.handleShortcut(.toggleMute) }
            Divider()
            Button(model.t("ActionFullscreen")) { model.handleShortcut(.toggleFullscreen) }
            Button(model.t("ActionExitFullscreen")) { model.handleShortcut(.exitFullscreenOrClose) }
            Divider()
            Button(model.t("ActionSpeedDown")) { model.handleShortcut(.speedDown) }
            Button(model.t("ActionSpeedUp")) { model.handleShortcut(.speedUp) }
            Button(model.t("ActionSpeedReset")) { model.handleShortcut(.speedReset) }
            Divider()
            Button(model.t("ActionCycleSubtitle")) { model.handleShortcut(.cycleSubtitle) }
            Button(model.t("ActionCycleAudio")) { model.handleShortcut(.cycleAudioTrack) }
            Button(model.t("ActionToggleSubVisibility")) { model.handleShortcut(.toggleSubtitleVisibility) }
            Divider()
            Button(model.t("ActionNext")) { model.handleShortcut(.nextItem) }
            Button(model.t("ActionPrevious")) { model.handleShortcut(.previousItem) }
            Divider()
            Button(model.t("ActionOpenSettings")) { model.handleShortcut(.openSettings) }
            Button(model.t("Library")) { model.handleShortcut(.navigateLibrary) }
            Button(model.t("NowPlaying")) { model.handleShortcut(.navigatePlayer) }
        }
    }
}
