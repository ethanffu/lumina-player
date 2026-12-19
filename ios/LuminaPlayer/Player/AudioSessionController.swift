import AVFoundation
import Foundation
import LuminaCoreKit

/// Owns the app's `AVAudioSession` configuration, activation and interruption
/// routing for background audio. Playback transitions are forwarded back to
/// `AppModel` as Rust bridge actions so the core controller stays the single
/// source of playback state (the host never pauses/resumes `AVPlayer` behind
/// the bridge).
final class AudioSessionController {
    private let session = AVAudioSession.sharedInstance()
    private var observers: [NSObjectProtocol] = []
    private var isActive = false
    private var wasPlayingBeforeInterruption = false

    /// Reads current playback status for interruption/route decisions.
    var isPlaying: (() -> Bool)?
    /// Dispatched when platform rules require pausing playback.
    var onPause: (() -> Void)?
    /// Dispatched when an interruption ends with `.shouldResume`.
    var onResume: (() -> Void)?
    /// Dispatched when the audio session must stop playback (media reset).
    var onStop: (() -> Void)?

    /// Configure the `.playback` category and install notifications. Safe to
    /// call once during app bootstrap; repeated calls re-apply the category.
    func configure() {
        configureCategory()
        installObservers()
    }

    /// Activate the session for AVPlayer audio/video playback. Idempotent.
    func activateForPlayback() {
        guard !isActive else { return }
        do {
            try session.setActive(true)
            isActive = true
        } catch {
            // Best-effort: playback still starts, but background audio may be
            // suspended by iOS until the next activation attempt.
            isActive = false
        }
    }

    /// Deactivate when playback stops/releases or the host is torn down.
    func deactivate() {
        guard isActive else { return }
        do {
            try session.setActive(false, options: [.notifyOthersOnDeactivation])
            isActive = false
        } catch {
            isActive = false
        }
    }

    /// Tear down observers and release the session on app/owner shutdown.
    func shutdown() {
        removeObservers()
        deactivate()
    }

    deinit {
        removeObservers()
    }

    private func configureCategory() {
        do {
            try session.setCategory(.playback, mode: .default, options: [])
        } catch {
            // Keep the current category on failure; AVPlayer local/direct URL
            // playback must continue even if session configuration fails.
        }
    }

    private func installObservers() {
        guard observers.isEmpty else { return }
        let center = NotificationCenter.default
        observers.append(
            center.addObserver(
                forName: AVAudioSession.interruptionNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                self?.handleInterruption(notification)
            }
        )
        observers.append(
            center.addObserver(
                forName: AVAudioSession.routeChangeNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                self?.handleRouteChange(notification)
            }
        )
        observers.append(
            center.addObserver(
                forName: AVAudioSession.mediaServicesWereResetNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                self?.handleMediaServicesReset()
            }
        )
    }

    private func removeObservers() {
        let center = NotificationCenter.default
        for observer in observers {
            center.removeObserver(observer)
        }
        observers.removeAll()
    }

    private func handleInterruption(_ notification: Notification) {
        guard let rawType = notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt,
              let type = AVAudioSession.InterruptionType(rawValue: rawType) else {
            return
        }
        switch type {
        case .began:
            let playing = isPlaying?() ?? false
            wasPlayingBeforeInterruption = playing
            if AudioSessionPolicy.interruptionAction(
                phase: .began,
                wasPlaying: playing,
                shouldResume: false
            ) == .pause {
                onPause?()
            }
        case .ended:
            let rawOptions = notification.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
            let options = AVAudioSession.InterruptionOptions(rawValue: rawOptions)
            let wasPlaying = wasPlayingBeforeInterruption
            wasPlayingBeforeInterruption = false
            let action = AudioSessionPolicy.interruptionAction(
                phase: .ended,
                wasPlaying: wasPlaying,
                shouldResume: options.contains(.shouldResume)
            )
            if action == .resume {
                activateForPlayback()
                onResume?()
            }
        @unknown default:
            break
        }
    }

    private func handleRouteChange(_ notification: Notification) {
        guard let rawReason = notification.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt,
              let reason = AVAudioSession.RouteChangeReason(rawValue: rawReason) else {
            return
        }
        let action = AudioSessionPolicy.routeChangeAction(
            oldDeviceUnavailable: reason == .oldDeviceUnavailable
        )
        if action == .pause, (isPlaying?() ?? false) {
            onPause?()
        }
    }

    private func handleMediaServicesReset() {
        // The audio session is invalidated by the system; stop through the
        // bridge so controller state is not left pretending to play, then
        // allow the next playback request to reconfigure/re-activate.
        isActive = false
        configureCategory()
        if isPlaying?() ?? false {
            onStop?()
        } else {
            onPause?()
        }
    }
}
