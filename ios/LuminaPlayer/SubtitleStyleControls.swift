import Foundation
import LuminaCoreKit
import SwiftUI

/// Basic external-subtitle style controls shared by Settings and the Player
/// style sheet. Every change is persisted through `set_subtitle_style`
/// (core config.toml) and UserDefaults for immediate overlay refresh.
struct SubtitleStyleControls: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        if model.supportsSubtitleStyle {
            Section {
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text(model.t("SettingsSubtitleScale"))
                        Spacer()
                        Text("\(Int(model.subtitleStyle.fontScalePercent.rounded()))%")
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                    Slider(value: scaleBinding, in: 50...250, step: 5)
                }
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text(model.t("SettingsSubtitlePosition"))
                        Spacer()
                        Text("\(Int(model.subtitleStyle.verticalMarginPercent.rounded()))%")
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                    Slider(value: marginBinding, in: 0...50, step: 1)
                }
                ColorPicker(selection: textColorBinding, supportsOpacity: false) {
                    Text(model.t("SettingsSubtitleColor"))
                }
                Toggle(isOn: outlineBinding) {
                    Text(model.t("SettingsSubtitleOutline"))
                }
                if model.subtitleStyle.outlineEnabled {
                    ColorPicker(selection: outlineColorBinding, supportsOpacity: false) {
                        Text(model.t("SettingsSubtitleBorderColor"))
                    }
                }
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text(model.t("SettingsSubtitleBgOpacity"))
                        Spacer()
                        Text("\(Int(model.subtitleStyle.backgroundOpacityPercent.rounded()))%")
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                    }
                    Slider(value: backgroundOpacityBinding, in: 0...85, step: 5)
                }
                Toggle(isOn: boldBinding) {
                    Text(model.t("SettingsSubtitleBold"))
                }
                Button {
                    model.resetSubtitleStyle()
                } label: {
                    Text(model.t("Reset"))
                }
                .pointerFeedback()
            } header: {
                Text(model.t("P2SubtitleStyling"))
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(model.t("P2SubtitleStylingHint"))
                    Text(model.t("SettingsSubtitleOverlayNote"))
                    Text(model.t("SettingsSubtitleRangeNote"))
                }
            }
        } else {
            Section(model.t("P2SubtitleStyling")) {
                Text(model.t("PlayerSubtitleOverlayUnavailable"))
                    .foregroundStyle(.secondary)
            }
        }
    }

    private var scaleBinding: Binding<Double> {
        Binding(
            get: { model.subtitleStyle.fontScalePercent },
            set: { value in
                var style = model.subtitleStyle
                style.fontScalePercent = value
                model.updateSubtitleStyle(style)
            }
        )
    }

    private var marginBinding: Binding<Double> {
        Binding(
            get: { model.subtitleStyle.verticalMarginPercent },
            set: { value in
                var style = model.subtitleStyle
                style.verticalMarginPercent = value
                model.updateSubtitleStyle(style)
            }
        )
    }

    private var textColorBinding: Binding<Color> {
        Binding(
            get: { Color(subtitleRGB: model.subtitleStyle.textColorRgb) },
            set: { color in
                var style = model.subtitleStyle
                style.textColorRgb = color.subtitleRGB
                model.updateSubtitleStyle(style)
            }
        )
    }

    private var outlineColorBinding: Binding<Color> {
        Binding(
            get: { Color(subtitleRGB: model.subtitleStyle.outlineColorRgb) },
            set: { color in
                var style = model.subtitleStyle
                style.outlineColorRgb = color.subtitleRGB
                model.updateSubtitleStyle(style)
            }
        )
    }

    private var outlineBinding: Binding<Bool> {
        Binding(
            get: { model.subtitleStyle.outlineEnabled },
            set: { value in
                var style = model.subtitleStyle
                style.outlineEnabled = value
                model.updateSubtitleStyle(style)
            }
        )
    }

    private var backgroundOpacityBinding: Binding<Double> {
        Binding(
            get: { model.subtitleStyle.backgroundOpacityPercent },
            set: { value in
                var style = model.subtitleStyle
                style.backgroundOpacityPercent = value
                model.updateSubtitleStyle(style)
            }
        )
    }

    private var boldBinding: Binding<Bool> {
        Binding(
            get: { model.subtitleStyle.bold },
            set: { value in
                var style = model.subtitleStyle
                style.bold = value
                model.updateSubtitleStyle(style)
            }
        )
    }
}
