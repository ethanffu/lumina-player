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
            bridgeSection
            appearanceSection
            SubtitleStyleControls()
            playbackDefaultsSection
            shortcutsSection
            platformFeaturesSection
            exemptSection
            aboutSection
        }
        .navigationTitle(model.t("SettingsTitle"))
    }

    private func settingRow(_ title: String, _ value: String) -> some View {
        HStack {
            Text(title)
            Spacer()
            Text(value)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.trailing)
        }
    }

    private var bridgeSection: some View {
        Section {
            settingRow(model.t("StatsStatus"), model.bridgeStatusText)
            if !model.bridgeDetailText.isEmpty {
                settingRow(model.t("SettingsDetail"), model.bridgeDetailText)
            }
            settingRow(model.t("SettingsCapabilities"), capabilitySummary)
            if let generic = model.capabilities?.genericCapabilities {
                settingRow(model.t("SettingsGenericFeatures"), "\(generic.features.count)")
                settingRow(
                    model.t("SettingsVolumeRange"),
                    "\(Int(generic.volumeMin.rounded()))–\(Int(generic.volumeMax.rounded()))%"
                )
                settingRow(
                    model.t("SettingsSpeedRange"),
                    String(
                        format: "%.2g×–%.2g×",
                        generic.speedRange.min,
                        generic.speedRange.max
                    )
                )
                settingRow(
                    model.t("SettingsHwDecode"),
                    generic.hwdec.modes.joined(separator: ", ")
                )
            }
        } header: {
            Text(model.t("SettingsBridge"))
        }
    }

    private var appearanceSection: some View {
        Section {
            if model.supportsThemes {
                Picker(selection: Binding(
                    get: { model.themeMode },
                    set: { model.updateThemeMode($0) }
                )) {
                    ForEach(AppThemeMode.allCases, id: \.self) { mode in
                        Text(model.t(mode.catalogKey)).tag(mode)
                    }
                } label: {
                    Text(model.t("SettingsThemeMode"))
                }
                Picker(selection: Binding(
                    get: { model.accentPalette },
                    set: { model.updateAccent($0) }
                )) {
                    ForEach(AccentPalette.allCases, id: \.self) { palette in
                        HStack {
                            Circle()
                                .fill(ThemeTokens.accent(palette).solid.color)
                                .frame(width: 14, height: 14)
                            Text(model.t(palette.catalogKey))
                        }
                        .tag(palette)
                    }
                } label: {
                    Text(model.t("SettingsAccent"))
                }
            } else {
                Text(model.t("SettingsUnavailable"))
                    .foregroundStyle(.secondary)
            }
            if model.supportsLocale {
                Picker(selection: Binding(
                    get: { model.appLocale },
                    set: { model.updateLocale($0) }
                )) {
                    Text(model.t("SettingsLanguageEn")).tag(AppLocale.en)
                    Text(model.t("SettingsLanguageZhCn")).tag(AppLocale.zhCn)
                } label: {
                    Text(model.t("SettingsLanguage"))
                }
            } else {
                Text(model.t("ExemptActionUnavailable"))
                    .foregroundStyle(.secondary)
            }
        } header: {
            Text(model.t("P2ThemeLocale"))
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                Text(model.t("P2ThemeLocaleHint"))
                Text(model.t("P2ThemeHint"))
                Text(model.t("P2LanguageHint"))
            }
        }
    }

    private var playbackDefaultsSection: some View {
        Section {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(model.t("SettingsVolume"))
                    Spacer()
                    Text("\(Int(model.defaultVolume.rounded()))%")
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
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
            Picker(selection: Binding(
                get: { model.defaultSpeed },
                set: { model.updateDefaultSpeed($0) }
            )) {
                ForEach(speedOptions, id: \.self) { speed in
                    Text(String(format: "%.2g×", speed)).tag(speed)
                }
            } label: {
                Text(model.t("SettingsSpeed"))
            }
            Toggle(isOn: Binding(
                get: { model.autoPlay },
                set: { model.updateAutoPlay($0) }
            )) {
                Text(model.t("SettingsAutoplay"))
            }
            Picker(selection: Binding(
                get: { model.repeatMode },
                set: { model.updateRepeatMode($0) }
            )) {
                Text(model.t("RepeatOff")).tag("off")
                Text(model.t("RepeatAll")).tag("repeat_all")
                Text(model.t("RepeatOne")).tag("repeat_one")
                Text(model.t("Shuffle")).tag("shuffle")
            } label: {
                Text(model.t("SettingsQueueMode"))
            }
        } header: {
            Text(model.t("SettingsPlaybackDefaults"))
        }
    }

    private var shortcutsSection: some View {
        Section {
            if model.supportsShortcuts {
                ForEach(ShortcutMapping.displayActions, id: \.self) { action in
                    settingRow(
                        model.t(action.catalogKey),
                        ShortcutMapping.displayString(for: action)
                    )
                    .pointerFeedback()
                }
            } else {
                Text(model.t("ShortcutUnavailable"))
                    .foregroundStyle(.secondary)
            }
        } header: {
            Text(model.t("P2KeyboardShortcuts"))
        } footer: {
            Text(model.t("P2ShortcutsHint"))
        }
    }

    private var platformFeaturesSection: some View {
        Section {
            settingRow(model.t("SettingsLocalPlayback"), flag(.localPlayback))
            settingRow(model.t("SettingsDirectUrls"), flag(.networkPlayback))
            settingRow(model.t("SettingsEmbeddedTrackSelection"), trackSelectionFlag)
            settingRow(model.t("SettingsExternalSubtitles"), flag(.externalSubtitles))
            settingRow(model.t("P2SubtitleStyling"), flag(.subtitleStyle))
            settingRow(model.t("SettingsAssStyling"), flag(.assStyling))
            settingRow(model.t("Chapters"), flag(.chapters))
            settingRow(model.t("SettingsAbLoop"), flag(.abLoop))
            settingRow(model.t("SettingsScreenshots"), flag(.screenshot))
            settingRow(model.t("SettingsAudioEqualizer"), flag(.audioEqualizer))
            settingRow(model.t("SettingsYtdlFfmpeg"), flag(.ytdl))
            settingRow(model.t("P2BackgroundAudio"), flag(.backgroundAudio))
            settingRow(model.t("MiniPlayerEntered"), flag(.miniPlayer))
            settingRow(model.t("P2PictureInPicture"), flag(.pictureInPicture))
            settingRow(model.t("P2MediaSession"), flag(.mediaSession))
        } header: {
            Text(model.t("SettingsPlatformFeatures"))
        } footer: {
            VStack(alignment: .leading, spacing: 4) {
                Text(model.t("P2BackgroundAudioHint"))
                Text(model.t("P2MiniPlayerHint"))
                Text(model.t("P2MediaSessionHint"))
                Text(model.t("P2SystemIntegrationHint"))
            }
        }
    }

    private var exemptSection: some View {
        Section {
            ForEach(ExemptionId.allCases, id: \.self) { exemption in
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Label(model.t(exemption.titleKey), systemImage: "nosign")
                        Spacer()
                        Text(model.t("ExemptActionUnavailable"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Text(model.t(exemption.unavailableKey))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Text(model.tf("ExemptExplanation", model.t(exemption.titleKey)))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    Text(model.t(exemption.hintKey))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                .padding(.vertical, 2)
                .accessibilityElement(children: .combine)
                .accessibilityLabel(model.t(exemption.titleKey))
                .accessibilityValue(model.t(exemption.unavailableKey))
            }
            Text(model.t("ExemptDisabledNote"))
                .font(.caption2)
                .foregroundStyle(.secondary)
        } header: {
            Text(model.t("ExemptSectionTitle"))
        } footer: {
            Text(model.t("ExemptExplanationHint"))
        }
    }

    private var aboutSection: some View {
        Section {
            settingRow(model.t("SettingsApp"), model.t("AppName"))
            settingRow(model.t("SettingsVersion"), "\(appVersion) (\(buildNumber))")
            settingRow(model.t("SettingsBundleId"), bundleIdentifier)
            settingRow(model.t("SettingsPlatform"), model.t("SettingsPlatformValue"))
        } header: {
            Text(model.t("SettingsAbout"))
        }
    }

    private var capabilitySummary: String {
        guard let capabilities = model.capabilities else {
            return model.t("SettingsNotLoaded")
        }
        let generic = capabilities.genericCapabilities
        let featureCount = generic?.features.count ?? capabilities.supportedCommands.count
        return "\(featureCount) \(model.t("SettingsGenericFeatures")), \(model.t("Volume")) ≤ \(capabilities.volumeMaxPercent)%"
    }

    private var trackSelectionFlag: String {
        guard let capabilities = model.capabilities else { return "-" }
        let audio = capabilities.supportsAudioTrackSelection
            ? model.t("Audio")
            : "\(model.t("Audio")) \(model.t("SettingsUnavailable"))"
        let subtitle = capabilities.supportsSubtitleTrackSelection
            ? model.t("TabSubtitles")
            : "\(model.t("TabSubtitles")) \(model.t("SettingsUnavailable"))"
        return "\(audio), \(subtitle)"
    }

    private func flag(_ feature: BridgeFeature) -> String {
        guard let capabilities = model.capabilities else {
            return "-"
        }
        // Prefer canonical/generic capabilities with legacy fallback so
        // degraded host features render as Unavailable.
        return capabilities.supportsFeature(feature)
            ? model.t("SettingsSupported")
            : model.t("SettingsUnavailable")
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
