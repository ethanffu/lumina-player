//! Shared theme token reference for native mobile shells (Compose, SwiftUI,
//! ArkUI) mirroring Lumina Player's accent palettes, HUD surfaces and text
//! roles.
//!
//! This module is an additive reference only: [`crate::theme`] remains the
//! source of truth for rendering, and the tokens here mirror the values from
//! [`crate::theme::accent_hsla`], [`crate::theme::palette_for`],
//! [`crate::theme::palette_for_mode`] and [`crate::theme::surface_hover_for_mode`].
//! The text roles mirror `controls::TEXT`, `controls::TEXT_MUTED` and the white
//! foreground used on solid accent buttons.
//!
//! # Machine-readable export
//!
//! The checked-in export lives at `crates/lumina-ui/assets/theme_tokens.tsv`
//! and is included as [`THEME_TOKENS_ASSET`]. It is tab-separated with the
//! columns `id`, `group`, `variant`, `role`, `h`, `s`, `l`, `a`, `r`, `g`, `b`,
//! `alpha`, `mapping`; comment lines start with `#`.
//!
//! * `id` is the stable token identifier (`accent.<name>.<role>`,
//!   `surface.<dark|light>.<role>` or `text.<role>`).
//! * `group` is `accent`, `surface` or `text`; `variant` is the accent name
//!   (`sky`, `violet`, `emerald`, `amber`, `rose`, `coral`), the surface mode
//!   (`dark` or `light`) or `any`.
//! * `h`, `s`, `l`, `a` are normalized `0..1` HSLA components.
//! * `r`, `g`, `b`, `alpha` are `0..255` RGBA bytes derived from the same
//!   `Hsla` value via `gpui::Rgba::from`.
//! * `mapping` names the source function or constant in `crates/lumina-ui`
//!   that defines the value. Accent tokens come from
//!   [`crate::theme::palette_for`] with the default HUD opacity; surface
//!   tokens come from [`crate::theme::palette_for_mode`] at the default
//!   [`HUD_OPACITY_DEFAULT`] and do not depend on the accent colour.
//! * [`AppThemeMode::System`] resolves [`AppThemeMode`] to the active OS
//!   light/dark appearance through [`mode_variant`]; `Dark` and `Light` map
//!   directly.
//!
//! The export is kept in sync with [`theme_tokens`] by tests in this module,
//! and the token values are checked against the `theme` functions.

use gpui::{Hsla, Rgba, hsla};
use lumina_core::{AccentColor, AppThemeMode};

use crate::theme::{accent_hsla, palette_for, palette_for_mode, surface_hover_for_mode};

/// Schema identifier for the checked-in theme token export.
pub const THEME_TOKENS_SCHEMA: &str = "lumina-ui.theme-tokens.v1";
/// Checked-in machine-readable theme token export.
pub const THEME_TOKENS_ASSET: &str = include_str!("../assets/theme_tokens.tsv");

/// Default HUD opacity used by the checked-in surface token values. Matches
/// `lumina_core::AppearanceConfig::default().hud_opacity`.
pub const HUD_OPACITY_DEFAULT: f32 = 0.85;
/// Minimum supported HUD opacity (inclusive), matching `theme::clamp_opacity`.
pub const HUD_OPACITY_MIN: f32 = 0.45;
/// Maximum supported HUD opacity (inclusive), matching `theme::clamp_opacity`.
pub const HUD_OPACITY_MAX: f32 = 0.98;

/// Foreground colour applied on solid accent buttons.
pub const ON_ACCENT_TEXT: Hsla = hsla(0.0, 0.0, 1.0, 1.0);

/// One exported theme token with stable identity and role metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeToken {
    /// Stable identifier (`accent.<name>.<role>`, `surface.<mode>.<role>` or
    /// `text.<role>`).
    pub id: String,
    /// Token group: `accent`, `surface` or `text`.
    pub group: &'static str,
    /// Accent name, surface mode (`dark`/`light`) or `any`.
    pub variant: &'static str,
    /// Semantic role name matching the palette/text role.
    pub role: &'static str,
    /// Normalized HSLA components (`h`, `s`, `l`, `a` in `0..1`).
    pub hsla: Hsla,
    /// Source function or constant in `crates/lumina-ui`.
    pub mapping: String,
}

impl ThemeToken {
    /// RGBA bytes (`0..255`) derived from [`Self::hsla`].
    pub fn rgba_bytes(&self) -> [u8; 4] {
        let rgba = Rgba::from(self.hsla);
        [to_u8(rgba.r), to_u8(rgba.g), to_u8(rgba.b), to_u8(rgba.a)]
    }
}

fn to_u8(component: f32) -> u8 {
    (component.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Resolve a theme mode preference to a `light`/`dark` surface token variant.
pub const fn mode_variant(mode: AppThemeMode, system_is_dark: bool) -> &'static str {
    match mode {
        AppThemeMode::System => {
            if system_is_dark {
                "dark"
            } else {
                "light"
            }
        }
        AppThemeMode::Dark => "dark",
        AppThemeMode::Light => "light",
    }
}

fn accent_enum_name(color: AccentColor) -> &'static str {
    match color {
        AccentColor::Sky => "Sky",
        AccentColor::Violet => "Violet",
        AccentColor::Emerald => "Emerald",
        AccentColor::Amber => "Amber",
        AccentColor::Rose => "Rose",
        AccentColor::Coral => "Coral",
    }
}

fn accent_tokens(color: AccentColor) -> [ThemeToken; 5] {
    let palette = palette_for(color, HUD_OPACITY_DEFAULT);
    let name = color.as_str();
    let enum_name = accent_enum_name(color);
    [
        ThemeToken {
            id: format!("accent.{name}.base"),
            group: "accent",
            variant: name,
            role: "accent",
            hsla: accent_hsla(color),
            mapping: format!("theme::accent_hsla(AccentColor::{enum_name})"),
        },
        ThemeToken {
            id: format!("accent.{name}.soft_bg"),
            group: "accent",
            variant: name,
            role: "accent_soft_bg",
            hsla: palette.accent_soft_bg,
            mapping: format!("theme::palette_for(AccentColor::{enum_name}, _).accent_soft_bg"),
        },
        ThemeToken {
            id: format!("accent.{name}.border"),
            group: "accent",
            variant: name,
            role: "accent_border",
            hsla: palette.accent_border,
            mapping: format!("theme::palette_for(AccentColor::{enum_name}, _).accent_border"),
        },
        ThemeToken {
            id: format!("accent.{name}.solid"),
            group: "accent",
            variant: name,
            role: "accent_solid",
            hsla: palette.accent_solid,
            mapping: format!("theme::palette_for(AccentColor::{enum_name}, _).accent_solid"),
        },
        ThemeToken {
            id: format!("accent.{name}.solid_hover"),
            group: "accent",
            variant: name,
            role: "accent_solid_hover",
            hsla: palette.accent_solid_hover,
            mapping: format!("theme::palette_for(AccentColor::{enum_name}, _).accent_solid_hover"),
        },
    ]
}

fn surface_tokens(dark: bool) -> [ThemeToken; 6] {
    let variant = if dark { "dark" } else { "light" };
    let palette = palette_for_mode(AccentColor::Sky, dark, HUD_OPACITY_DEFAULT);
    [
        ThemeToken {
            id: format!("surface.{variant}.hover"),
            group: "surface",
            variant,
            role: "surface_hover",
            hsla: surface_hover_for_mode(dark),
            mapping: format!("theme::surface_hover_for_mode({dark})"),
        },
        surface_token(variant, "hud_panel_bg", palette.hud_panel_bg, dark),
        surface_token(variant, "menu_bg", palette.menu_bg, dark),
        surface_token(variant, "modal_bg", palette.modal_bg, dark),
        surface_token(variant, "osd_bg", palette.osd_bg, dark),
        surface_token(variant, "stats_bg", palette.stats_bg, dark),
    ]
}

fn surface_token(variant: &'static str, role: &'static str, hsla: Hsla, dark: bool) -> ThemeToken {
    ThemeToken {
        id: format!("surface.{variant}.{role}"),
        group: "surface",
        variant,
        role,
        hsla,
        mapping: format!("theme::palette_for_mode(_, {dark}, HUD_OPACITY_DEFAULT).{role}"),
    }
}

/// Complete exported theme token list in deterministic order: accent palettes
/// in [`AccentColor::ALL`] order, dark and light surfaces, then text roles.
pub fn theme_tokens() -> Vec<ThemeToken> {
    let mut tokens = Vec::with_capacity(45);
    for color in AccentColor::ALL {
        tokens.extend(accent_tokens(color));
    }
    tokens.extend(surface_tokens(true));
    tokens.extend(surface_tokens(false));
    tokens.extend([
        ThemeToken {
            id: "text.on_surface.primary".to_string(),
            group: "text",
            variant: "any",
            role: "on_surface_primary",
            hsla: crate::controls::TEXT,
            mapping: "controls::TEXT".to_string(),
        },
        ThemeToken {
            id: "text.on_surface.muted".to_string(),
            group: "text",
            variant: "any",
            role: "on_surface_muted",
            hsla: crate::controls::TEXT_MUTED,
            mapping: "controls::TEXT_MUTED".to_string(),
        },
        ThemeToken {
            id: "text.on_accent".to_string(),
            group: "text",
            variant: "any",
            role: "on_accent",
            hsla: ON_ACCENT_TEXT,
            mapping: "white foreground on accent_solid / accent_solid_hover buttons".to_string(),
        },
    ]);
    tokens
}

/// Render [`theme_tokens`] in the checked-in TSV export format.
pub fn theme_tokens_tsv() -> String {
    let mut out = String::new();
    out.push_str(&format!("# schema: {THEME_TOKENS_SCHEMA}\n"));
    out.push_str(
        "# format: tab-separated columns: id, group, variant, role, h, s, l, a, r, g, b, alpha, mapping\n",
    );
    out.push_str(
        "# h/s/l/a are normalized 0..1 HSLA components; r/g/b/alpha are 0..255 RGBA bytes.\n",
    );
    out.push_str(
        "# variants: accent name (sky, violet, emerald, amber, rose, coral), surface mode (dark, light), or any.\n",
    );
    out.push_str(&format!(
        "# surface.* tokens use theme::palette_for_mode at HUD_OPACITY_DEFAULT ({HUD_OPACITY_DEFAULT:.2}); accent.* tokens come from theme::accent_hsla / theme::palette_for.\n"
    ));
    out.push_str(
        "# AppThemeMode::System uses the OS appearance to choose surface.dark.* or surface.light.*; Dark and Light map directly.\n",
    );
    for token in theme_tokens() {
        let rgba = token.rgba_bytes();
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}\t{}\t{}\t{}\n",
            token.id,
            token.group,
            token.variant,
            token.role,
            token.hsla.h,
            token.hsla.s,
            token.hsla.l,
            token.hsla.a,
            rgba[0],
            rgba[1],
            rgba[2],
            rgba[3],
            token.mapping,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use lumina_core::AppearanceConfig;

    fn find_token<'a>(tokens: &'a [ThemeToken], id: &str) -> &'a ThemeToken {
        tokens
            .iter()
            .find(|token| token.id == id)
            .unwrap_or_else(|| panic!("missing theme token {id}"))
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= 0.0006
    }

    fn assert_hsla_eq(actual: Hsla, expected: Hsla, label: &str) {
        assert!(
            close(actual.h, expected.h)
                && close(actual.s, expected.s)
                && close(actual.l, expected.l)
                && close(actual.a, expected.a),
            "{label}: {actual:?} != {expected:?}"
        );
    }

    #[test]
    fn exported_theme_tokens_match_generated_asset() {
        assert_eq!(THEME_TOKENS_ASSET, theme_tokens_tsv());
    }

    #[test]
    #[ignore = "regenerates crates/lumina-ui/assets/theme_tokens.tsv"]
    fn regenerate_theme_tokens_asset() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/theme_tokens.tsv");
        std::fs::write(path, theme_tokens_tsv()).expect("write theme token asset");
    }

    #[test]
    fn exported_theme_tokens_parse_and_have_unique_ids() {
        let tokens = theme_tokens();
        let mut parsed = 0usize;
        let mut ids = HashSet::new();
        for line in THEME_TOKENS_ASSET.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let columns: Vec<&str> = line.split('\t').collect();
            assert_eq!(columns.len(), 13, "unexpected token row: {line}");
            let id = columns[0];
            assert!(!id.is_empty(), "empty token id");
            assert!(ids.insert(id.to_string()), "duplicate token id {id}");
            let token = find_token(&tokens, id);
            assert_eq!(token.group, columns[1]);
            assert_eq!(token.variant, columns[2]);
            assert_eq!(token.role, columns[3]);
            let components: Vec<f32> = columns[4..8]
                .iter()
                .map(|value| value.parse::<f32>().unwrap())
                .collect();
            assert_eq!(components.len(), 4);
            assert!(close(components[0], token.hsla.h), "{id} hue");
            assert!(close(components[1], token.hsla.s), "{id} saturation");
            assert!(close(components[2], token.hsla.l), "{id} lightness");
            assert!(close(components[3], token.hsla.a), "{id} alpha");
            let rgba: Vec<u8> = columns[8..12]
                .iter()
                .map(|value| value.parse::<u8>().unwrap())
                .collect();
            assert_eq!(rgba, token.rgba_bytes().to_vec(), "{id} rgba");
            assert_eq!(token.mapping, columns[12]);
            parsed += 1;
        }
        assert_eq!(parsed, theme_tokens().len());
        assert_eq!(parsed, 6 * 5 + 2 * 6 + 3);
    }

    #[test]
    fn accent_tokens_match_theme_functions_and_six_distinct_accents() {
        let tokens = theme_tokens();
        let mut accent_bases = Vec::new();
        for color in AccentColor::ALL {
            let name = color.as_str();
            let palette = palette_for(color, HUD_OPACITY_DEFAULT);
            assert_hsla_eq(
                find_token(&tokens, &format!("accent.{name}.base")).hsla,
                accent_hsla(color),
                "accent base",
            );
            assert_hsla_eq(
                find_token(&tokens, &format!("accent.{name}.soft_bg")).hsla,
                palette.accent_soft_bg,
                "accent soft bg",
            );
            assert_hsla_eq(
                find_token(&tokens, &format!("accent.{name}.border")).hsla,
                palette.accent_border,
                "accent border",
            );
            assert_hsla_eq(
                find_token(&tokens, &format!("accent.{name}.solid")).hsla,
                palette.accent_solid,
                "accent solid",
            );
            assert_hsla_eq(
                find_token(&tokens, &format!("accent.{name}.solid_hover")).hsla,
                palette.accent_solid_hover,
                "accent solid hover",
            );
            accent_bases.push((palette.accent.h * 1000.0).round() as i32);
        }
        accent_bases.sort_unstable();
        accent_bases.dedup();
        assert_eq!(accent_bases.len(), 6, "expected six distinct accent hues");
    }

    #[test]
    fn surface_tokens_match_light_dark_palettes_and_opacity_clamping() {
        let tokens = theme_tokens();
        for dark in [true, false] {
            let variant = if dark { "dark" } else { "light" };
            let palette = palette_for_mode(AccentColor::Sky, dark, HUD_OPACITY_DEFAULT);
            assert_hsla_eq(
                find_token(&tokens, &format!("surface.{variant}.hover")).hsla,
                surface_hover_for_mode(dark),
                "surface hover",
            );
            assert_hsla_eq(
                find_token(&tokens, &format!("surface.{variant}.hover")).hsla,
                palette.surface_hover,
                "surface hover palette",
            );
            for (role, expected) in [
                ("hud_panel_bg", palette.hud_panel_bg),
                ("menu_bg", palette.menu_bg),
                ("modal_bg", palette.modal_bg),
                ("osd_bg", palette.osd_bg),
                ("stats_bg", palette.stats_bg),
            ] {
                assert_hsla_eq(
                    find_token(&tokens, &format!("surface.{variant}.{role}")).hsla,
                    expected,
                    role,
                );
            }
            assert!((palette.hud_panel_bg.a - HUD_OPACITY_DEFAULT).abs() < 1e-4);
        }

        let dark = find_token(&tokens, "surface.dark.hud_panel_bg").hsla;
        let light = find_token(&tokens, "surface.light.hud_panel_bg").hsla;
        assert!(
            dark.l < light.l,
            "light surfaces should use a lighter panel"
        );
        assert_hsla_eq(
            find_token(&tokens, "surface.dark.osd_bg").hsla,
            find_token(&tokens, "surface.light.osd_bg").hsla,
            "osd bg stays mode-independent",
        );

        let low = palette_for(AccentColor::Sky, HUD_OPACITY_MIN);
        assert!((low.hud_panel_bg.a - HUD_OPACITY_MIN).abs() < 1e-4);
        let high = palette_for(AccentColor::Sky, HUD_OPACITY_MAX);
        assert!((high.hud_panel_bg.a - HUD_OPACITY_MAX).abs() < 1e-4);
        let below = palette_for_mode(AccentColor::Sky, true, 0.1);
        assert!((below.hud_panel_bg.a - HUD_OPACITY_MIN).abs() < 1e-4);
        let above = palette_for_mode(AccentColor::Sky, false, 5.0);
        assert!((above.hud_panel_bg.a - HUD_OPACITY_MAX).abs() < 1e-4);
        assert_eq!(AppearanceConfig::default().hud_opacity, HUD_OPACITY_DEFAULT);
    }

    #[test]
    fn text_roles_and_theme_modes_are_mapped() {
        let tokens = theme_tokens();
        assert_eq!(
            find_token(&tokens, "text.on_surface.primary").hsla,
            crate::controls::TEXT
        );
        assert_eq!(
            find_token(&tokens, "text.on_surface.muted").hsla,
            crate::controls::TEXT_MUTED
        );
        assert_eq!(find_token(&tokens, "text.on_accent").hsla, ON_ACCENT_TEXT);
        assert_eq!(
            ON_ACCENT_TEXT,
            hsla(0.0, 0.0, 1.0, 1.0),
            "on-accent foreground should be opaque white"
        );

        assert_eq!(mode_variant(AppThemeMode::System, true), "dark");
        assert_eq!(mode_variant(AppThemeMode::System, false), "light");
        assert_eq!(mode_variant(AppThemeMode::Dark, false), "dark");
        assert_eq!(mode_variant(AppThemeMode::Light, true), "light");
        for mode in AppThemeMode::ALL {
            let variant = mode_variant(mode, true);
            assert!(
                find_token(&tokens, &format!("surface.{variant}.hud_panel_bg")).variant == variant
            );
        }
    }
}
