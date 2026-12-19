import Foundation
import LuminaCoreKit
import SwiftUI

/// Persistent compact playback bar shown across the app shell while media is
/// loaded (capability-gated). State is read from the Rust snapshot and
/// controls dispatch the same bridge actions as the full player.
struct MiniPlayerBar: View {
    @Environment(AppModel.self) private var model
    @Environment(\.colorScheme) private var colorScheme
    let onExpand: () -> Void

    private var snapshot: BridgeSnapshot? {
        model.snapshot
    }

    private var isPlaying: Bool {
        snapshot?.status == "playing"
    }

    private var duration: Double {
        max(snapshot?.duration ?? 0.0, 0.0)
    }

    private var position: Double {
        guard let raw = snapshot?.position, raw.isFinite else { return 0.0 }
        if duration > 0 {
            return min(max(raw, 0.0), duration)
        }
        return max(raw, 0.0)
    }

    private var title: String {
        if let raw = snapshot?.title, !raw.isEmpty {
            return raw
        }
        return model.t("NowPlaying")
    }

    private var subtitle: String? {
        let artist = snapshot?.artist?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let album = snapshot?.album?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let parts = [artist, album].filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    var body: some View {
        VStack(spacing: 0) {
            if duration > 0 {
                ProgressView(value: min(max(position, 0.0), duration), total: duration)
                    .progressViewStyle(.linear)
                    .tint(model.accentColor)
            }
            HStack(spacing: 12) {
                Button(action: onExpand) {
                    HStack(spacing: 10) {
                        Image(systemName: snapshot?.hasVideo == true ? "film" : "music.note")
                            .font(.title3)
                            .frame(width: 30, height: 30)
                            .background(
                                model.accentColor.opacity(0.18),
                                in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                            )
                        VStack(alignment: .leading, spacing: 2) {
                            Text(title)
                                .font(.subheadline.weight(.semibold))
                                .lineLimit(1)
                            if let subtitle {
                                Text(subtitle)
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(model.t("MiniPlayerEntered")))
                .pointerFeedback()

                Button {
                    model.togglePlayPause()
                } label: {
                    Image(systemName: isPlaying ? "pause.fill" : "play.fill")
                        .font(.title3)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(Text(model.t(isPlaying ? "Pause" : "Play")))
                .pointerFeedback()

                Button {
                    model.nextTrack()
                } label: {
                    Image(systemName: "forward.end.fill")
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(Text(model.t("Next")))
                .pointerFeedback()

                Button {
                    model.stopPlayback()
                } label: {
                    Image(systemName: "stop.fill")
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(Text(model.t("StatusStopped")))
                .pointerFeedback()

                Button(action: onExpand) {
                    Image(systemName: "chevron.up")
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(Text(model.t("MiniPlayerEntered")))
                .pointerFeedback()
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .background(Color(rgba: model.surfaceTokens(for: colorScheme).hudPanelBg))
        .overlay(alignment: .top) {
            Divider()
        }
    }
}
