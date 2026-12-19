import Foundation

// Theme token values copied from crates/lumina-ui/assets/theme_tokens.tsv
// (schema: lumina-ui.theme-tokens.v1). The values are embedded here so the iOS
// target has no build-time dependency on lumina-ui; keep them in sync with the
// TSV when Prism updates the shared token table.

/// One RGBA color token (0...255 bytes).
public struct RGBAColor: Codable, Equatable, Hashable, Sendable {
    public let r: UInt8
    public let g: UInt8
    public let b: UInt8
    public let a: UInt8

    public init(r: UInt8, g: UInt8, b: UInt8, a: UInt8) {
        self.r = r
        self.g = g
        self.b = b
        self.a = a
    }

    public var red: Double { Double(r) / 255.0 }
    public var green: Double { Double(g) / 255.0 }
    public var blue: Double { Double(b) / 255.0 }
    public var alpha: Double { Double(a) / 255.0 }
    public var rgbHex: UInt32 {
        (UInt32(r) << 16) | (UInt32(g) << 8) | UInt32(b)
    }
    public init(rgbHex: UInt32, alpha: UInt8 = 255) {
        self.r = UInt8((rgbHex >> 16) & 0xFF)
        self.g = UInt8((rgbHex >> 8) & 0xFF)
        self.b = UInt8(rgbHex & 0xFF)
        self.a = alpha
    }
}

/// App colour theme preference (`system` follows the OS appearance).
public enum AppThemeMode: String, CaseIterable, Codable, Hashable, Sendable {
    case system
    case dark
    case light

    public var catalogKey: String {
        switch self {
        case .system: return "SettingsThemeSystem"
        case .dark: return "SettingsThemeDark"
        case .light: return "SettingsThemeLight"
        }
    }
}

/// Accent palette ids from the shared theme token table.
public enum AccentPalette: String, CaseIterable, Codable, Hashable, Sendable {
    case sky
    case violet
    case emerald
    case amber
    case rose
    case coral

    public var catalogKey: String {
        switch self {
        case .sky: return "AccentSky"
        case .violet: return "AccentViolet"
        case .emerald: return "AccentEmerald"
        case .amber: return "AccentAmber"
        case .rose: return "AccentRose"
        case .coral: return "AccentCoral"
        }
    }
}

/// Accent-derived tokens (`accent.<name>.*`).
public struct AccentTokens: Equatable, Sendable {
    public let base: RGBAColor
    public let softBg: RGBAColor
    public let border: RGBAColor
    public let solid: RGBAColor
    public let solidHover: RGBAColor
}

/// Surface tokens (`surface.dark.*` / `surface.light.*`).
public struct SurfaceTokens: Equatable, Sendable {
    public let hover: RGBAColor
    public let hudPanelBg: RGBAColor
    public let menuBg: RGBAColor
    public let modalBg: RGBAColor
    public let osdBg: RGBAColor
    public let statsBg: RGBAColor
}

/// Text-on-surface tokens (`text.*`).
public struct TextTokens: Equatable, Sendable {
    public let onSurfacePrimary: RGBAColor
    public let onSurfaceMuted: RGBAColor
    public let onAccent: RGBAColor
}

/// Shared theme token lookup mirroring Prism's `lumina-ui.theme-tokens.v1` TSV.
public enum ThemeTokens {
    public static let schemaId = "lumina-ui.theme-tokens.v1"
    public static let hudOpacityDefault: Double = 0.85

    public static func accent(_ palette: AccentPalette) -> AccentTokens {
        switch palette {
        case .sky:
            return AccentTokens(
                base: RGBAColor(r: 96, g: 177, b: 251, a: 255),
                softBg: RGBAColor(r: 96, g: 177, b: 251, a: 56),
                border: RGBAColor(r: 96, g: 177, b: 251, a: 140),
                solid: RGBAColor(r: 29, g: 121, b: 205, a: 230),
                solidHover: RGBAColor(r: 49, g: 144, b: 232, a: 255)
            )
        case .violet:
            return AccentTokens(
                base: RGBAColor(r: 170, g: 110, b: 247, a: 255),
                softBg: RGBAColor(r: 170, g: 110, b: 247, a: 56),
                border: RGBAColor(r: 170, g: 110, b: 247, a: 140),
                solid: RGBAColor(r: 107, g: 34, b: 201, a: 230),
                solidHover: RGBAColor(r: 130, g: 53, b: 227, a: 255)
            )
        case .emerald:
            return AccentTokens(
                base: RGBAColor(r: 76, g: 240, b: 161, a: 255),
                softBg: RGBAColor(r: 76, g: 240, b: 161, a: 56),
                border: RGBAColor(r: 76, g: 240, b: 161, a: 140),
                solid: RGBAColor(r: 39, g: 196, b: 120, a: 230),
                solidHover: RGBAColor(r: 58, g: 222, b: 144, a: 255)
            )
        case .amber:
            return AccentTokens(
                base: RGBAColor(r: 251, g: 195, b: 86, a: 255),
                softBg: RGBAColor(r: 251, g: 195, b: 86, a: 56),
                border: RGBAColor(r: 251, g: 195, b: 86, a: 140),
                solid: RGBAColor(r: 205, g: 145, b: 29, a: 230),
                solidHover: RGBAColor(r: 232, g: 170, b: 49, a: 255)
            )
        case .rose:
            return AccentTokens(
                base: RGBAColor(r: 244, g: 108, b: 157, a: 255),
                softBg: RGBAColor(r: 244, g: 108, b: 157, a: 56),
                border: RGBAColor(r: 244, g: 108, b: 157, a: 140),
                solid: RGBAColor(r: 197, g: 38, b: 95, a: 230),
                solidHover: RGBAColor(r: 223, g: 57, b: 117, a: 255)
            )
        case .coral:
            return AccentTokens(
                base: RGBAColor(r: 247, g: 131, b: 95, a: 255),
                softBg: RGBAColor(r: 247, g: 131, b: 95, a: 56),
                border: RGBAColor(r: 247, g: 131, b: 95, a: 140),
                solid: RGBAColor(r: 201, g: 74, b: 34, a: 230),
                solidHover: RGBAColor(r: 227, g: 95, b: 53, a: 255)
            )
        }
    }

    public static func surface(_ mode: AppThemeMode, systemIsDark: Bool) -> SurfaceTokens {
        let dark: Bool
        switch mode {
        case .dark: dark = true
        case .light: dark = false
        case .system: dark = systemIsDark
        }
        if dark {
            return SurfaceTokens(
                hover: RGBAColor(r: 255, g: 255, b: 255, a: 31),
                hudPanelBg: RGBAColor(r: 17, g: 18, b: 24, a: 217),
                menuBg: RGBAColor(r: 18, g: 18, b: 23, a: 217),
                modalBg: RGBAColor(r: 19, g: 20, b: 27, a: 217),
                osdBg: RGBAColor(r: 15, g: 15, b: 15, a: 217),
                statsBg: RGBAColor(r: 15, g: 15, b: 21, a: 217)
            )
        }
        return SurfaceTokens(
            hover: RGBAColor(r: 0, g: 0, b: 0, a: 20),
            hudPanelBg: RGBAColor(r: 21, g: 22, b: 30, a: 217),
            menuBg: RGBAColor(r: 22, g: 23, b: 29, a: 217),
            modalBg: RGBAColor(r: 24, g: 24, b: 33, a: 217),
            osdBg: RGBAColor(r: 15, g: 15, b: 15, a: 217),
            statsBg: RGBAColor(r: 19, g: 20, b: 27, a: 217)
        )
    }

    public static let text = TextTokens(
        onSurfacePrimary: RGBAColor(r: 255, g: 255, b: 255, a: 230),
        onSurfaceMuted: RGBAColor(r: 255, g: 255, b: 255, a: 140),
        onAccent: RGBAColor(r: 255, g: 255, b: 255, a: 255)
    )
}
