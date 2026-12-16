//! IINA-style immersive dark HUD: custom borderless title bar, auto-hiding
//! transport controls, progress/volume sliders and speed / audio / dual
//! subtitle popup menus.

use gpui::prelude::*;
use gpui::{
    Div, FontWeight, ParentElement, StatefulInteractiveElement, Styled, div, hsla, px, rgba,
};
use gpui_kit_assets::IconName;

use crate::theme::UiPalette;
pub(crate) const TEXT: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.90);
pub(crate) const TEXT_MUTED: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.55);
const BOOKMARK_COLOR: gpui::Hsla = hsla(0.11, 0.95, 0.60, 0.95);

fn icon_button(
    id: &'static str,
    icon: IconName,
    active: bool,
    palette: UiPalette,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(34.))
        .rounded_md()
        .text_size(px(18.))
        .text_color(if active { palette.accent } else { TEXT })
        .when(active, |el| el.bg(palette.accent_soft_bg))
        .hover(|style| {
            style
                .bg(hsla(0.0, 0.0, 1.0, 0.14))
                .text_color(rgba(0xffffffff))
        })
        .active(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.22)))
        .cursor_pointer()
        .child(icon)
}

fn window_button(id: &'static str, icon: IconName, danger: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded_md()
        .text_size(px(16.))
        .text_color(hsla(0.0, 0.0, 1.0, 0.82))
        .cursor_pointer()
        .hover(move |style| {
            if danger {
                style
                    .bg(hsla(0.0, 0.75, 0.5, 0.92))
                    .text_color(rgba(0xffffffff))
            } else {
                style
                    .bg(hsla(0.0, 0.0, 1.0, 0.14))
                    .text_color(rgba(0xffffffff))
            }
        })
        .child(icon)
}

fn text_button(
    id: impl Into<gpui::ElementId>,
    label: String,
    active: bool,
    palette: UiPalette,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.))
        .px(px(9.))
        .rounded_md()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { palette.accent } else { TEXT })
        .when(active, |el| el.bg(palette.accent_soft_bg))
        .hover(|style| {
            style
                .bg(hsla(0.0, 0.0, 1.0, 0.14))
                .text_color(rgba(0xffffffff))
        })
        .cursor_pointer()
        .child(label)
}

fn compact_icon_button(
    id: &'static str,
    icon: IconName,
    palette: UiPalette,
) -> gpui::Stateful<Div> {
    icon_button(id, icon, false, palette)
        .size(px(30.))
        .text_size(px(15.))
}

fn chip_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    active: bool,
    palette: UiPalette,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(24.))
        .px(px(7.))
        .rounded_md()
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .bg(hsla(0.0, 0.0, 1.0, 0.07))
        .text_color(if active { palette.accent } else { TEXT })
        .when(active, |el| el.bg(palette.accent_soft_bg))
        .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.16)))
        .cursor_pointer()
        .child(label.into())
}

fn rgb(hex: u32) -> gpui::Rgba {
    gpui::rgb(hex)
}

/// OpenType `tnum` features so changing time labels keep a stable width.
pub(crate) fn tabular_figures() -> gpui::FontFeatures {
    gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".to_string(), 1)]))
}

/// Localized tooltip label plus the active keybinding chord, when bound.
/// `bindings` is resolved once per render to avoid rebuilding the full map
/// for every tooltip.
pub(crate) fn tooltip_text(
    locale: crate::i18n::Locale,
    bindings: &std::collections::BTreeMap<String, String>,
    key: crate::i18n::Key,
    action: Option<&str>,
) -> String {
    let label = crate::i18n::translate(locale, key);
    crate::keymap::tooltip_with_shortcut_from_bindings(label, bindings, action)
}

/// Attach a hover tooltip using the shared gpui-component tooltip view.
pub(crate) fn with_tooltip(
    el: gpui::Stateful<Div>,
    text: impl Into<String>,
) -> gpui::Stateful<Div> {
    let text = text.into();
    el.tooltip(move |window, cx| {
        gpui_component::tooltip::Tooltip::new(text.clone()).build(window, cx)
    })
}

mod hud;
mod menus;
mod title_bar;

pub use hud::render_hud;
pub use menus::render_menu;
pub use title_bar::render_title_bar;
