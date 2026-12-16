use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, div, hsla, linear_color_stop, linear_gradient, px, rgba,
};
use gpui_kit_assets::IconName;
use lumina_core::{SleepTimerMode, format_duration};
use std::time::Instant;

use super::{BOOKMARK_COLOR, rgb, tooltip_text, window_button, with_tooltip};
use crate::i18n::{self, Key};
use crate::player::{MenuKind, PlayerView};
use crate::theme::palette;

/// Top borderless title bar: app mark, media title, hardware-decoding badge
/// and custom window buttons. The left area doubles as the window drag handle.
pub fn render_title_bar(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let snapshot = view.controller.snapshot();
    let config = view.controller.config().clone();
    let resolved_bindings = config.resolved_keybindings();
    let palette = palette(cx, &config.appearance);
    let locale = view.locale;
    let title = if snapshot.title.trim().is_empty() {
        i18n::translate(locale, Key::AppName).to_string()
    } else {
        locale.fmt(Key::NewWindowTitle, &[&snapshot.title])
    };
    let badge = snapshot.hwdec_badge();
    let software_decoding = badge == "SW";
    let badge_label = if software_decoding {
        i18n::translate(locale, Key::HwBadgeSoftware).to_string()
    } else {
        locale.fmt(Key::HwBadge, &[&badge])
    };
    let badge_color = if software_decoding {
        hsla(0.0, 0.0, 0.78, 0.88)
    } else {
        hsla(0.42, 0.9, 0.62, 1.0)
    };
    let hwdec_badge = with_tooltip(
        div()
            .id("title-hwdec-badge")
            .flex_shrink_0()
            .px(px(7.))
            .py(px(2.))
            .rounded_md()
            .bg(palette.hud_panel_bg)
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.14))
            .text_size(px(10.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(badge_color)
            .cursor_pointer()
            .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.16)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(MenuKind::HwDec, cx);
            }))
            .child(badge_label),
        tooltip_text(locale, &resolved_bindings, Key::HardwareDecoding, None),
    );
    let sleep_pill = snapshot.sleep_timer.is_active().then(|| {
        let label = match snapshot.sleep_timer.mode {
            SleepTimerMode::Duration { remaining_secs } => format_duration(remaining_secs as f64),
            SleepTimerMode::EndOfFile => {
                i18n::translate(locale, Key::SleepTimerEofShort).to_string()
            }
            SleepTimerMode::Off => String::new(),
        };
        with_tooltip(
            div()
                .id("title-sleep-timer-pill")
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .px(px(7.))
                .py(px(2.))
                .rounded_md()
                .bg(hsla(0.11, 0.9, 0.52, 0.22))
                .border_1()
                .border_color(hsla(0.11, 0.95, 0.60, 0.55))
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(BOOKMARK_COLOR)
                .cursor_pointer()
                .hover(|style| style.bg(hsla(0.11, 0.9, 0.52, 0.34)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.stop_propagation()),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_menu(MenuKind::SleepTimer, cx);
                }))
                .child(div().text_size(px(11.)).child(IconName::Timer))
                .child(label),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::SleepTimer,
                Some("toggle_sleep_timer"),
            ),
        )
    });
    // --- Profiles & Workflow ---
    let profile_badge = snapshot.active_profile.as_ref().map(|name| {
        let display_name = i18n::profile_name_label(locale, name);
        let label = locale.fmt(Key::ProfileBadge, &[&display_name]);
        div()
            .id("title-profile-badge")
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .max_w(px(150.))
            .px(px(7.))
            .py(px(2.))
            .rounded_md()
            .bg(palette.accent_soft_bg)
            .border_1()
            .border_color(palette.accent_border)
            .text_size(px(10.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.accent)
            .cursor_pointer()
            .hover(move |style| style.bg(palette.accent_soft_bg))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(MenuKind::Video, cx);
            }))
            .child(div().text_size(px(11.)).child(IconName::Layers))
            .child(div().truncate().child(label))
    });
    let sidebar_icon = if view.sidebar_visible {
        IconName::PanelRightClose
    } else {
        IconName::PanelRightOpen
    };

    div()
        .id("title-bar")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(46.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .pl(px(12.))
        .pr(px(8.))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(hsla(0.0, 0.0, 0.0, 0.72), 0.0),
            linear_color_stop(hsla(0.0, 0.0, 0.0, 0.0), 1.0),
        ))
        .on_hover(cx.listener(|this, hovered: &bool, _, _cx| {
            this.title_bar_hovered = *hovered;
            if *hovered {
                this.last_mouse_activity = Instant::now();
            }
        }))
        .child(
            div()
                .id("title-drag-region")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        this.show_controls(cx);
                        if event.click_count >= 2 {
                            this.action_toggle_fullscreen(window, cx);
                        } else {
                            window.start_window_move();
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.show_controls(cx);
                        window.show_window_menu(event.position);
                    }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(22.))
                        .rounded_md()
                        .bg(linear_gradient(
                            135.0,
                            linear_color_stop(rgb(0x5b8cff), 0.0),
                            linear_color_stop(rgb(0xa855f7), 1.0),
                        ))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xffffffff))
                        .child("L"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(0xffffffe6))
                        .child(title),
                )
                // --- Profiles & Workflow ---
                .children(profile_badge)
                .child(hwdec_badge)
                .children(sleep_pill),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.))
                .child(with_tooltip(
                    window_button(
                        "title-pin",
                        if view.always_on_top {
                            IconName::PinOff
                        } else {
                            IconName::Pin
                        },
                        false,
                    )
                    .when(view.always_on_top, |el| {
                        el.text_color(palette.accent).bg(palette.accent_soft_bg)
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle_always_on_top(window, cx);
                    })),
                    tooltip_text(
                        locale,
                        &resolved_bindings,
                        Key::CtxAlwaysOnTop,
                        Some("toggle_always_on_top"),
                    ),
                ))
                // --- Profiles & Workflow ---
                .child(with_tooltip(
                    window_button("title-command-palette", IconName::Command, false).on_click(
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_command_palette_modal(window, cx);
                        }),
                    ),
                    tooltip_text(
                        locale,
                        &resolved_bindings,
                        Key::ActionOpenCommandPalette,
                        Some("open_command_palette"),
                    ),
                ))
                .child(with_tooltip(
                    window_button("title-search", IconName::Search, false).on_click(cx.listener(
                        |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_global_search_modal(window, cx);
                        },
                    )),
                    tooltip_text(
                        locale,
                        &resolved_bindings,
                        Key::GlobalSearchTitle,
                        Some("global_search"),
                    ),
                ))
                .child(with_tooltip(
                    window_button(
                        "title-favorite",
                        if snapshot.is_favorite {
                            IconName::Heart
                        } else {
                            IconName::HeartOff
                        },
                        false,
                    )
                    .when(snapshot.is_favorite, |el| {
                        el.text_color(palette.accent).bg(palette.accent_soft_bg)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.toggle_current_favorite();
                        this.apply_and_show(events, cx);
                    })),
                    tooltip_text(
                        locale,
                        &resolved_bindings,
                        if snapshot.is_favorite {
                            Key::Unfavorite
                        } else {
                            Key::Favorite
                        },
                        Some("toggle_favorite"),
                    ),
                ))
                .child(with_tooltip(
                    window_button("title-mini-player", IconName::PictureInPicture, false).on_click(
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.toggle_mini_player(window, cx);
                        }),
                    ),
                    tooltip_text(
                        locale,
                        &resolved_bindings,
                        Key::CtxMiniPlayer,
                        Some("toggle_mini_player"),
                    ),
                ))
                .child(with_tooltip(
                    window_button("title-sidebar", sidebar_icon, false).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.toggle_sidebar(window, cx);
                        },
                    )),
                    tooltip_text(
                        locale,
                        &resolved_bindings,
                        Key::CtxPlaylistSidebar,
                        Some("toggle_sidebar"),
                    ),
                ))
                .child(with_tooltip(
                    window_button("title-settings", IconName::Settings, false).on_click(
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_settings_modal(window, cx);
                        }),
                    ),
                    tooltip_text(
                        locale,
                        &resolved_bindings,
                        Key::SettingsTitle,
                        Some("open_settings"),
                    ),
                ))
                .child(with_tooltip(
                    window_button("title-fullscreen", IconName::Maximize2, false).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.action_toggle_fullscreen(window, cx);
                        }),
                    ),
                    tooltip_text(
                        locale,
                        &resolved_bindings,
                        Key::CtxFullscreen,
                        Some("fullscreen"),
                    ),
                ))
                .child(with_tooltip(
                    window_button("title-minimize", IconName::Minus, false)
                        .on_click(cx.listener(|_, _, window, _| window.minimize_window())),
                    tooltip_text(locale, &resolved_bindings, Key::TooltipMinimize, None),
                ))
                .child(with_tooltip(
                    window_button("title-close", IconName::Close, true).on_click(cx.listener(
                        |this, _, window, cx| {
                            cx.stop_propagation();
                            this.request_close_window(window, cx);
                        },
                    )),
                    tooltip_text(locale, &resolved_bindings, Key::Close, None),
                )),
        )
        .into_any_element()
}
