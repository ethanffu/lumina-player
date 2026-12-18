import Foundation
import LuminaCoreKit
import SwiftUI

struct SettingsView: View {
    @Environment(AppModel.self) private var model

    private var speedOptions: [Double] {
        let range = model.effectiveSpeedRange
        let presets = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0]
        var values = presets.filter { $0 >= range.min && $0 <= range.max }
        if !values.contains(where: { abs($0 - model.defaultSpeed) < 0.001 }) {
            values.append(model.defaultSpeed)
        }
        values.sort()
        return values
    }

    var body: some View {
        Form {
            Section("Bridge") {
                LabeledContent("Status") {
                    Text(model.bridgeStatusText)
                        .foregroundStyle(.secondary)
                }
                if !model.bridgeDetailText.isEmpty {
                    LabeledContent("Detail") {
                        Text(model.bridgeDetailText)
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.trailing)
                    }
                }
                LabeledContent("Capabilities") {
                    Text(capabilitySummary)
                        .foregroundStyle(.secondary)
                }
                if let generic = model.capabilities?.genericCapabilities {
                    LabeledContent("Generic Features", value: "\(generic.features.count)")
                    LabeledContent(
                        "Volume Range",
                        value: "\(Int(generic.volumeMin.rounded()))–\(Int(generic.volumeMax.rounded()))%"
                    )
                    LabeledContent(
                        "Speed Range",
                        value: String(
                            format: "%.2g×–%.2g×",
                            generic.speedRange.min,
                            generic.speedRange.max
                        )
                    )
                    LabeledContent(
                        "HW Decode",
                        value: generic.hwdec.modes.joined(separator: ", ")
                    )
                }
            }

            Section("Playback Defaults") {
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("Default Volume")
                        Spacer()
                        Text("\(Int(model.defaultVolume.rounded()))%")
                            .foregroundStyle(.secondary)
                    }
                    Slider(
                        value: Binding(
                            get: { model.defaultVolume },
                            set: { model.updateDefaultVolume($0) }
                        ),
                        in: 0...max(model.maxVolume, 1.0)
                    )
                    .disabled(model.maxVolume <= 0)
                }
                Picker(
                    "Default Speed",
                    selection: Binding(
                        get: { model.defaultSpeed },
                        set: { model.updateDefaultSpeed($0) }
                    )
                ) {
                    ForEach(speedOptions, id: \.self) { speed in
                        Text(String(format: "%.2g×", speed)).tag(speed)
                    }
                }
                Toggle(
                    "Autoplay on Open",
                    isOn: Binding(
                        get: { model.autoPlay },
                        set: { model.updateAutoPlay($0) }
                    )
                )
                Picker(
                    "Queue Mode",
                    selection: Binding(
                        get: { model.repeatMode },
                        set: { model.updateRepeatMode($0) }
                    )
                ) {
                    Text("Off (advance to next)").tag("off")
                    Text("Repeat All").tag("repeat_all")
                    Text("Repeat One").tag("repeat_one")
                    Text("Shuffle").tag("shuffle")
                }
            }

            Section("Platform Features") {
                LabeledContent("Local playback", value: flag(.localPlayback))
                LabeledContent("Direct URLs / HLS", value: flag(.networkPlayback))
                LabeledContent("Embedded track selection", value: trackSelectionFlag)
                LabeledContent("External subtitles", value: flag(.externalSubtitles))
                LabeledContent("ASS styling", value: flag(.assStyling))
                LabeledContent("Chapters", value: flag(.chapters))
                LabeledContent("A-B loop", value: flag(.abLoop))
                LabeledContent("Screenshots", value: flag(.screenshot))
                LabeledContent("Audio equalizer", value: flag(.audioEqualizer))
                LabeledContent("yt-dlp / ffmpeg", value: flag(.ytdl))
            }

            Section("About") {
                LabeledContent("App", value: "Lumina Player")
                LabeledContent("Version", value: "\(appVersion) (\(buildNumber))")
                LabeledContent("Bundle ID", value: bundleIdentifier)
                LabeledContent("Platform", value: "iOS / iPadOS 18.0+")
            }
        }
        .navigationTitle("Settings")
    }

    private var capabilitySummary: String {
        guard let capabilities = model.capabilities else {
            return "Not loaded"
        }
        let generic = capabilities.genericCapabilities
        let featureCount = generic?.features.count ?? capabilities.supportedCommands.count
        return "\(featureCount) features, volume ≤ \(capabilities.volumeMaxPercent)%"
    }

    private var trackSelectionFlag: String {
        guard let capabilities = model.capabilities else { return "-" }
        if let generic = capabilities.genericCapabilities {
            let audio = generic.supportsAudioTrackSelection ? "audio" : "audio unavailable"
            let subtitle = generic.supportsSubtitleTrackSelection ? "subtitles" : "subtitles unavailable"
            return "\(audio), \(subtitle)"
        }
        return capabilities.supports(.trackSelection) ? "Supported" : "Unavailable"
    }

    private func flag(_ feature: BridgeFeature) -> String {
        guard let capabilities = model.capabilities else {
            return "-"
        }
        return capabilities.supports(feature) ? "Supported" : "Unavailable"
    }

    private var appVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.1.0"
    }

    private var buildNumber: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "1"
    }

    private var bundleIdentifier: String {
        Bundle.main.bundleIdentifier ?? "io.github.ethanffu.luminaplayer"
    }
}
