import AVFoundation
import SwiftUI
import UIKit

/// `UIView` backed by `AVPlayerLayer` for the player surface.
final class PlayerLayerView: UIView {
    override class var layerClass: AnyClass {
        AVPlayerLayer.self
    }

    var playerLayer: AVPlayerLayer {
        layer as! AVPlayerLayer
    }
}

/// SwiftUI wrapper around `AVPlayerLayer`; UIKit/AVFoundation owns the video
/// surface while the Rust contract owns playback state.
struct PlayerSurfaceView: UIViewRepresentable {
    let player: AVPlayer
    var onLayerReady: ((AVPlayerLayer) -> Void)? = nil

    func makeUIView(context: Context) -> PlayerLayerView {
        let view = PlayerLayerView()
        view.backgroundColor = .black
        view.playerLayer.player = player
        view.playerLayer.videoGravity = .resizeAspect
        onLayerReady?(view.playerLayer)
        return view
    }

    func updateUIView(_ uiView: PlayerLayerView, context: Context) {
        if uiView.playerLayer.player !== player {
            uiView.playerLayer.player = player
        }
        onLayerReady?(uiView.playerLayer)
    }
}
