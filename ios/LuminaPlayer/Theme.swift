import Foundation
import LuminaCoreKit
import SwiftUI
import UIKit

extension Color {
    init(rgba: RGBAColor) {
        self.init(
            .sRGB,
            red: rgba.red,
            green: rgba.green,
            blue: rgba.blue,
            opacity: rgba.alpha
        )
    }

    init(subtitleRGB: UInt32) {
        self.init(
            .sRGB,
            red: Double((subtitleRGB >> 16) & 0xFF) / 255.0,
            green: Double((subtitleRGB >> 8) & 0xFF) / 255.0,
            blue: Double(subtitleRGB & 0xFF) / 255.0,
            opacity: 1.0
        )
    }

    /// Convert a SwiftUI Color to 24-bit RGB for the shared subtitle style.
    var subtitleRGB: UInt32 {
        let uiColor = UIColor(self)
        var red: CGFloat = 1.0
        var green: CGFloat = 1.0
        var blue: CGFloat = 1.0
        var alpha: CGFloat = 1.0
        if uiColor.getRed(&red, green: &green, blue: &blue, alpha: &alpha) {
            let r = UInt32((min(max(red, 0.0), 1.0) * 255.0).rounded())
            let g = UInt32((min(max(green, 0.0), 1.0) * 255.0).rounded())
            let b = UInt32((min(max(blue, 0.0), 1.0) * 255.0).rounded())
            return (r << 16) | (g << 8) | b
        }
        return 0x00FF_FFFF
    }
}

extension RGBAColor {
    var color: Color { Color(rgba: self) }
}

/// Pointer/focus feedback shared by interactive controls. Keeps touch behavior
/// unchanged while giving hardware pointer/keyboard users a visible highlight.
struct PointerFeedbackModifier: ViewModifier {
    func body(content: Content) -> some View {
        content.hoverEffect(.highlight)
    }
}

extension View {
    func pointerFeedback() -> some View {
        modifier(PointerFeedbackModifier())
    }
}
