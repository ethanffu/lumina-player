import Foundation
import LuminaCoreKit
import SwiftUI

/// Styled overlay for external sidecar subtitle cues (`lumina-mobile-core`
/// `SubtitleStyle` fields). Embedded legible tracks continue to render through
/// AVFoundation's `AVMediaSelectionGroup`; this view applies only to the
/// active external subtitle document from the Rust bridge snapshot.
struct SubtitleOverlayView: View {
    let cue: ActiveSubtitleCue
    let style: SubtitleStyle

    var body: some View {
        GeometryReader { geometry in
            let clamped = style.clamped()
            let height = Double(geometry.size.height)
            let baseSize = min(max(height * 0.085, 16.0), 34.0)
            let fontSize = baseSize * clamped.fontScalePercent / 100.0
            let margin = CGFloat(height * clamped.verticalMarginPercent / 100.0)
            VStack(spacing: 0) {
                switch clamped.alignment {
                case .top:
                    subtitleText(fontSize: CGFloat(fontSize), style: clamped)
                        .padding(.top, margin)
                    Spacer(minLength: 0)
                case .middle:
                    Spacer(minLength: 0)
                    subtitleText(fontSize: CGFloat(fontSize), style: clamped)
                    Spacer(minLength: 0)
                case .bottom:
                    Spacer(minLength: 0)
                    subtitleText(fontSize: CGFloat(fontSize), style: clamped)
                        .padding(.bottom, margin)
                }
            }
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .allowsHitTesting(false)
    }

    @ViewBuilder
    private func baseText(
        fontSize: CGFloat,
        textColor: Color,
        italic: Bool
    ) -> some View {
        let text = Text(verbatim: cue.text)
            .font(.system(size: fontSize, weight: style.bold ? .bold : .regular))
            .foregroundColor(textColor)
            .multilineTextAlignment(.center)
        if italic {
            text.italic()
        } else {
            text
        }
    }

    @ViewBuilder
    private func subtitleText(fontSize: CGFloat, style: SubtitleStyle) -> some View {
        let textColor = Color(subtitleRGB: style.textColorRgb)
        let outlineColor = Color(subtitleRGB: style.outlineColorRgb)
        let background = Color(subtitleRGB: style.backgroundColorRgb)
            .opacity(style.backgroundOpacityPercent / 100.0)
        Group {
            if style.outlineEnabled {
                baseText(fontSize: fontSize, textColor: textColor, italic: style.italic)
                    .shadow(color: outlineColor, radius: 0, x: 1.2, y: 0)
                    .shadow(color: outlineColor, radius: 0, x: -1.2, y: 0)
                    .shadow(color: outlineColor, radius: 0, x: 0, y: 1.2)
                    .shadow(color: outlineColor, radius: 0, x: 0, y: -1.2)
            } else {
                baseText(fontSize: fontSize, textColor: textColor, italic: style.italic)
                    .shadow(color: .black.opacity(0.85), radius: 2, x: 0, y: 1)
            }
        }
        .lineLimit(nil)
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(
            RoundedRectangle(cornerRadius: 6, style: .continuous)
                .fill(background)
        )
    }
}
