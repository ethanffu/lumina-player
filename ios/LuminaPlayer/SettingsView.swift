import SwiftUI
import LuminaCoreKit

struct SettingsView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        List {
            Section("Bridge") {
                LabeledContent("Status") {
                    Text(model.bridgeStatusText)
                        .foregroundStyle(.secondary)
                }
                LabeledContent("Capabilities") {
                    Text(capabilitySummary)
                        .foregroundStyle(.secondary)
                }
            }

            Section("Feature scope") {
                LabeledContent("Local playback", value: flag(.localPlayback))
                LabeledContent("Direct URLs / HLS", value: flag(.networkPlayback))
                LabeledContent("External subtitles", value: flag(.externalSubtitles))
                LabeledContent("ASS styling", value: flag(.assStyling))
                LabeledContent("Chapters", value: flag(.chapters))
                LabeledContent("A-B loop", value: flag(.abLoop))
                LabeledContent("Screenshots", value: flag(.screenshot))
                LabeledContent("Track selection", value: flag(.trackSelection))
                LabeledContent("Audio equalizer", value: flag(.audioEqualizer))
                LabeledContent("yt-dlp / ffmpeg", value: flag(.ytdl))
            }

            Section("About") {
                LabeledContent("App", value: "Lumina Player")
                LabeledContent("Version", value: "0.1.0")
                LabeledContent("Bundle ID", value: "io.github.ethanffu.luminaplayer")
                LabeledContent("Platform", value: "iOS / iPadOS 18.0+")
            }
        }
        .navigationTitle("Settings")
    }

    private var capabilitySummary: String {
        guard let capabilities = model.capabilities else {
            return "Not loaded (P0 placeholder)"
        }
        return "\(capabilities.supportedCommands.count) commands, volume <= \(capabilities.volumeMaxPercent)%"
    }

    private func flag(_ feature: BridgeFeature) -> String {
        guard let capabilities = model.capabilities else {
            return "-"
        }
        return capabilities.supports(feature) ? "Supported" : "Unavailable"
    }
}
