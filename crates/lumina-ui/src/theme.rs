//! Dynamic HUD palette derived from the configured accent colour and HUD
//! opacity, plus theme-mode application helpers.

use gpui::{App, Context, Hsla, Window, hsla};
use gpui_component::{ActiveTheme as _, Theme, ThemeMode};
use lumina_core::{AccentColor, AppThemeMode, AppearanceConfig};

use crate::player::PlayerView;

/// Resolved colours shared by HUD, menus, modals, overlays and the mini player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPalette {
    pub accent: Hsla,
    pub accent_soft_bg: Hsla,
    pub accent_border: Hsla,
    pub accent_solid: Hsla,
    pub accent_solid_hover: Hsla,
    pub surface_hover: Hsla,
    pub hud_panel_bg: Hsla,
    pub menu_bg: Hsla,
    pub modal_bg: Hsla,
    pub osd_bg: Hsla,
    pub stats_bg: Hsla,
}

/// Base accent colour for each configured accent palette.
pub fn accent_hsla(color: AccentColor) -> Hsla {
    match color {
        AccentColor::Sky => hsla(0.58, 0.95, 0.68, 1.0),
        AccentColor::Violet => hsla(0.74, 0.90, 0.70, 1.0),
        AccentColor::Emerald => hsla(0.42, 0.85, 0.62, 1.0),
        AccentColor::Amber => hsla(0.11, 0.95, 0.66, 1.0),
        AccentColor::Rose => hsla(0.94, 0.86, 0.69, 1.0),
        AccentColor::Coral => hsla(0.04, 0.90, 0.67, 1.0),
    }
}

fn clamp_opacity(opacity: f32) -> f32 {
    if !opacity.is_finite() {
        0.85
    } else {
        opacity.clamp(0.45, 0.98)
    }
}

/// Theme-aware hover wash for surface buttons and controls. Dark surfaces
/// lift with a light wash, while light surfaces darken so the hover state
/// stays visible instead of blending into the background.
pub fn surface_hover_for_mode(dark: bool) -> Hsla {
    if dark {
        hsla(0.0, 0.0, 1.0, 0.12)
    } else {
        hsla(0.0, 0.0, 0.0, 0.08)
    }
}

/// Pure palette computation (clamps `hud_opacity` to `0.45..=0.98`).
pub fn palette_for(accent_color: AccentColor, hud_opacity: f32) -> UiPalette {
    let base = accent_hsla(accent_color);
    let hue = base.h;
    let opacity = clamp_opacity(hud_opacity);
    UiPalette {
        accent: base,
        accent_soft_bg: hsla(hue, base.s, base.l, 0.22),
        accent_border: hsla(hue, base.s, base.l, 0.55),
        accent_solid: hsla(hue, (base.s * 0.79).clamp(0.0, 1.0), 0.46, 0.9),
        accent_solid_hover: hsla(hue, (base.s * 0.84).clamp(0.0, 1.0), 0.55, 1.0),
        surface_hover: surface_hover_for_mode(true),
        hud_panel_bg: hsla(0.65, 0.16, 0.08, opacity),
        menu_bg: hsla(0.65, 0.14, 0.08, opacity),
        modal_bg: hsla(0.65, 0.16, 0.09, opacity),
        osd_bg: hsla(0.0, 0.0, 0.06, opacity),
        stats_bg: hsla(0.65, 0.18, 0.07, opacity),
    }
}

/// Pure palette computation for a specific light/dark mode. Mirrors the
/// values [`palette`] resolves from the active GPUI theme so shared token
/// exports and mobile shells can reference light/dark surfaces without a
/// window context.
pub fn palette_for_mode(accent_color: AccentColor, dark: bool, hud_opacity: f32) -> UiPalette {
    let mut colors = palette_for(accent_color, hud_opacity);
    let opacity = clamp_opacity(hud_opacity);
    colors.surface_hover = surface_hover_for_mode(dark);
    if dark {
        colors.hud_panel_bg = hsla(0.65, 0.16, 0.08, opacity);
        colors.menu_bg = hsla(0.65, 0.14, 0.08, opacity);
        colors.modal_bg = hsla(0.65, 0.16, 0.09, opacity);
        colors.stats_bg = hsla(0.65, 0.18, 0.07, opacity);
    } else {
        colors.hud_panel_bg = hsla(0.65, 0.16, 0.10, opacity);
        colors.menu_bg = hsla(0.65, 0.14, 0.10, opacity);
        colors.modal_bg = hsla(0.65, 0.16, 0.11, opacity);
        colors.stats_bg = hsla(0.65, 0.18, 0.09, opacity);
    }
    colors
}

/// Palette for the current application context. Reads `cx.theme()` so panel
/// lightness tracks the active light/dark theme mode.
pub fn palette(cx: &Context<PlayerView>, appearance: &AppearanceConfig) -> UiPalette {
    palette_for_mode(
        appearance.accent_color,
        cx.theme().mode.is_dark(),
        appearance.hud_opacity,
    )
}

/// Apply the configured theme mode to GPUI components.
pub fn apply_theme_mode(mode: AppThemeMode, window: &mut Window, cx: &mut App) {
    match mode {
        AppThemeMode::System => Theme::sync_system_appearance(Some(window), cx),
        AppThemeMode::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
        AppThemeMode::Light => Theme::change(ThemeMode::Light, Some(window), cx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_six_accent_palettes_are_distinct_and_valid() {
        let mut accents = Vec::new();
        for color in AccentColor::ALL {
            let palette = palette_for(color, 0.85);
            assert_eq!(palette.accent.a, 1.0);
            assert!((palette.hud_panel_bg.a - 0.85).abs() < 1e-4);
            assert!((palette.menu_bg.a - 0.85).abs() < 1e-4);
            assert!((palette.modal_bg.a - 0.85).abs() < 1e-4);
            assert!((palette.osd_bg.a - 0.85).abs() < 1e-4);
            assert!((palette.stats_bg.a - 0.85).abs() < 1e-4);
            assert!(palette.accent_soft_bg.a > 0.0 && palette.accent_soft_bg.a < 1.0);
            assert!(palette.accent_border.a > 0.0 && palette.accent_border.a < 1.0);
            accents.push((palette.accent.h * 1000.0).round() as i32);
        }
        accents.sort_unstable();
        accents.dedup();
        assert_eq!(accents.len(), 6);
    }

    #[test]
    fn hud_opacity_is_clamped_and_non_finite_falls_back() {
        let low = palette_for(AccentColor::Sky, 0.1);
        assert!((low.hud_panel_bg.a - 0.45).abs() < 1e-4);
        let high = palette_for(AccentColor::Sky, 5.0);
        assert!((high.hud_panel_bg.a - 0.98).abs() < 1e-4);
        let nan = palette_for(AccentColor::Sky, f32::NAN);
        assert!((nan.hud_panel_bg.a - 0.85).abs() < 1e-4);
    }

    #[test]
    fn surface_hover_contrasts_in_dark_and_light_modes() {
        let dark = surface_hover_for_mode(true);
        let light = surface_hover_for_mode(false);
        assert_eq!(dark, hsla(0.0, 0.0, 1.0, 0.12));
        assert_eq!(light, hsla(0.0, 0.0, 0.0, 0.08));
        assert!(dark.l > 0.9);
        assert!(light.l < 0.1);
        assert!(dark.a >= 0.08);
        assert!(light.a >= 0.06);
        assert_eq!(palette_for(AccentColor::Sky, 0.85).surface_hover, dark);
    }
}
