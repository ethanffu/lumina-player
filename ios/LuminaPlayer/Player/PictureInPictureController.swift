import AVFoundation
import AVKit
import Foundation
import LuminaCoreKit

/// Wraps `AVPictureInPictureController` for the active `AVPlayerLayer`.
/// Capability/device/video gating is resolved by
/// `PictureInPicturePolicy.availability(...)` in LuminaCoreKit before the
/// control is exposed; playback continues through the same `AVPlayer` when PiP
/// starts and the restore callback expands the in-app player surface.
final class PictureInPictureController: NSObject, AVPictureInPictureControllerDelegate {
    /// Runtime device/simulator support reported by AVKit.
    static var isDeviceSupported: Bool {
        AVPictureInPictureController.isPictureInPictureSupported()
    }

    /// Called when the user restores the PiP window back to the app UI.
    var onRestore: (() -> Void)?
    /// Called when PiP starts/stops or fails to start.
    var onActiveChanged: ((Bool) -> Void)?

    private(set) var isActive = false
    private var controller: AVPictureInPictureController?
    private var attachedLayer: AVPlayerLayer?

    /// Attach the active player layer. Reattaches only when the surface layer
    /// changes and PiP is not currently active (preserving active playback).
    func attach(playerLayer: AVPlayerLayer) {
        guard Self.isDeviceSupported else { return }
        if attachedLayer === playerLayer {
            return
        }
        if controller?.isPictureInPictureActive == true {
            return
        }
        controller = AVPictureInPictureController(playerLayer: playerLayer)
        guard controller != nil else { return }
        controller?.delegate = self
        attachedLayer = playerLayer
    }

    /// True when the attached controller can start PiP right now.
    var isPossible: Bool {
        controller?.isPictureInPicturePossible ?? false
    }

    /// Start or stop picture-in-picture. No-op when unavailable or not yet
    /// possible (the UI hides/disables the control via capability gating).
    func toggle() {
        guard Self.isDeviceSupported, let controller else { return }
        if controller.isPictureInPictureActive {
            controller.stopPictureInPicture()
        } else if controller.isPictureInPicturePossible {
            controller.startPictureInPicture()
        }
    }

    /// Detach the delegate and stop PiP during owner deinit.
    func shutdown() {
        controller?.delegate = nil
        if controller?.isPictureInPictureActive == true {
            controller?.stopPictureInPicture()
        }
        controller = nil
        attachedLayer = nil
        isActive = false
    }

    // MARK: - AVPictureInPictureControllerDelegate

    func pictureInPictureControllerWillStartPictureInPicture(
        _ pictureInPictureController: AVPictureInPictureController
    ) {
        isActive = true
        onActiveChanged?(true)
    }

    func pictureInPictureControllerDidStartPictureInPicture(
        _ pictureInPictureController: AVPictureInPictureController
    ) {
        isActive = true
        onActiveChanged?(true)
    }

    func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        failedToStartPictureInPictureWithError error: Error
    ) {
        isActive = false
        onActiveChanged?(false)
        _ = error
    }

    func pictureInPictureControllerWillStopPictureInPicture(
        _ pictureInPictureController: AVPictureInPictureController
    ) {
        isActive = false
        onActiveChanged?(false)
    }

    func pictureInPictureControllerDidStopPictureInPicture(
        _ pictureInPictureController: AVPictureInPictureController
    ) {
        isActive = false
        onActiveChanged?(false)
    }

    func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        restoreUserInterfaceForPictureInPictureStopWithCompletionHandler completionHandler: @escaping (Bool) -> Void
    ) {
        onRestore?()
        completionHandler(true)
    }
}
