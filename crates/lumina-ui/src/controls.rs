//! IINA-style immersive dark HUD: custom borderless title bar, auto-hiding
//! transport controls, progress/volume sliders and speed / audio / dual
//! subtitle popup menus.

use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, StatefulInteractiveElement, Styled, div, hsla,
    linear_color_stop, linear_gradient, px, relative, rgba,
};
use gpui_component::slider::Slider;
use gpui_component::switch::Switch;
use gpui_kit_assets::IconName;
use lumina_core::{
    AspectRatio, AudioEqPreset, AudioNormalization, DeinterlaceMode, EQ_BAND_FREQS, HwDecMode,
    PlaybackStatus, RepeatMode, ScreenshotMode, SleepTimerAction, SleepTimerMode, ToneMappingMode,
    VIDEO_PAN_STEP, VIDEO_ZOOM_STEP,
    backend::{AUDIO_DELAY_STEP_SECS, SPEED_PRESETS},
    format_duration, format_speed,
};

use crate::i18n::{self, Key};
use crate::player::{MenuKind, PlayerView};
use crate::theme::{UiPalette, palette};
const TEXT: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.90);
const TEXT_MUTED: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.55);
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

/// Top borderless title bar: app mark, media title, hardware-decoding badge
/// and custom window buttons. The left area doubles as the window drag handle.
pub fn render_title_bar(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let snapshot = view.controller.snapshot();
    let palette = palette(cx, &view.controller.config().appearance);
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
    let hwdec_badge = div()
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
        .child(badge_label);
    let sleep_pill = snapshot.sleep_timer.is_active().then(|| {
        let label = match snapshot.sleep_timer.mode {
            SleepTimerMode::Duration { remaining_secs } => format_duration(remaining_secs as f64),
            SleepTimerMode::EndOfFile => {
                i18n::translate(locale, Key::SleepTimerEofShort).to_string()
            }
            SleepTimerMode::Off => String::new(),
        };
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
            .child(label)
    });
    let sidebar_icon = if view.sidebar_visible {
        IconName::PanelRightClose
    } else {
        IconName::PanelRightOpen
    };

    div()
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
                .child(hwdec_badge)
                .children(sleep_pill),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.))
                .child(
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
                )
                .child(
                    window_button("title-search", IconName::Search, false).on_click(cx.listener(
                        |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_global_search_modal(window, cx);
                        },
                    )),
                )
                .child(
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
                )
                .child(
                    window_button("title-mini-player", IconName::PictureInPicture, false).on_click(
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.toggle_mini_player(window, cx);
                        }),
                    ),
                )
                .child(
                    window_button("title-sidebar", sidebar_icon, false)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
                )
                .child(
                    window_button("title-settings", IconName::Settings, false).on_click(
                        cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_settings_modal(window, cx);
                        }),
                    ),
                )
                .child(
                    window_button("title-fullscreen", IconName::Maximize2, false).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.action_toggle_fullscreen(window, cx);
                        }),
                    ),
                )
                .child(
                    window_button("title-minimize", IconName::Minus, false)
                        .on_click(cx.listener(|_, _, window, _| window.minimize_window())),
                )
                .child(
                    window_button("title-close", IconName::Close, true).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.shutdown(Some(window));
                            window.remove_window();
                            cx.quit();
                        },
                    )),
                ),
        )
        .into_any_element()
}

fn rgb(hex: u32) -> gpui::Rgba {
    gpui::rgb(hex)
}

fn render_seek_preview(
    view: &PlayerView,
    snapshot: &lumina_core::PlayerSnapshot,
    palette: UiPalette,
) -> Option<AnyElement> {
    let hover = view.seek_hover?;
    let duration = snapshot.duration;
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let position = hover.position_secs.clamp(0.0, duration);
    let chapter_title = snapshot
        .chapters
        .iter()
        .rposition(|chapter| chapter.start_secs <= position + 1e-3)
        .and_then(|index| snapshot.chapters.get(index))
        .map(|chapter| chapter.label())
        .filter(|label| !label.trim().is_empty());
    let tolerance = (duration * 0.015).max(2.0);
    let nearest_bookmark = snapshot
        .bookmarks
        .iter()
        .filter(|bookmark| (bookmark.position_secs - position).abs() <= tolerance)
        .min_by(|a, b| {
            (a.position_secs - position)
                .abs()
                .total_cmp(&(b.position_secs - position).abs())
        });
    let bookmark_label = nearest_bookmark.map(|bookmark| {
        let label = bookmark.label.trim();
        if label.is_empty() {
            format_duration(bookmark.position_secs)
        } else {
            label.to_string()
        }
    });

    let thumbnail = view.hover_thumbnail.clone();
    let has_detail = chapter_title.is_some() || bookmark_label.is_some();
    let card_width = if thumbnail.is_some() {
        216.0
    } else if has_detail {
        200.0
    } else {
        96.0
    };
    let bar_width = view.seek_bar_bounds.get().size.width.as_f32();
    let left = if bar_width > 0.0 {
        (hover.fraction * bar_width - card_width / 2.0)
            .clamp(0.0, (bar_width - card_width).max(0.0))
    } else {
        0.0
    };

    let mut card = div()
        .absolute()
        .bottom(px(26.))
        .left(px(left))
        .w(px(card_width))
        .p(px(8.))
        .rounded_lg()
        .bg(palette.menu_bg)
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.16))
        .shadow_2xl()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.));

    if let Some(image) = thumbnail {
        let size = image.size(0);
        let source_w = size.width.0.max(0) as f32;
        let source_h = size.height.0.max(0) as f32;
        let (display_w, display_h) = if source_w > 0.0 && source_h > 0.0 {
            let scale = (200.0 / source_w).min(1.0);
            (source_w * scale, source_h * scale)
        } else {
            (200.0, 112.0)
        };
        card = card.child(
            div()
                .flex()
                .justify_center()
                .rounded_md()
                .overflow_hidden()
                .border_1()
                .border_color(hsla(0.0, 0.0, 1.0, 0.14))
                .child(gpui::img(image).w(px(display_w)).h(px(display_h))),
        );
    }
    card = card.child(
        div()
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgba(0xffffffff))
            .child(format_duration(position)),
    );
    if let Some(chapter) = chapter_title {
        card = card.child(
            div()
                .max_w(px(184.))
                .truncate()
                .text_size(px(10.5))
                .text_color(hsla(0.0, 0.0, 1.0, 0.72))
                .child(chapter),
        );
    }
    if let Some(label) = bookmark_label {
        card = card.child(
            div()
                .max_w(px(184.))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .child(div().size(px(5.)).rounded_full().bg(BOOKMARK_COLOR))
                .child(
                    div()
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(BOOKMARK_COLOR)
                        .child(label),
                ),
        );
    }
    Some(card.into_any_element())
}

/// Bottom auto-hiding HUD: seek slider with live time labels and transport /
/// volume / speed / track / subtitle / repeat / sidebar buttons.
pub fn render_hud(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let snapshot = view.controller.snapshot();
    let palette = palette(cx, &view.controller.config().appearance);
    let locale = view.locale;
    let playing = matches!(
        snapshot.status,
        PlaybackStatus::Playing | PlaybackStatus::Loading
    );
    let displayed = view.displayed_position();
    let duration = snapshot.duration;
    let time_now = format_duration(displayed);
    let time_total = format_duration(duration);

    let mute_icon = if snapshot.muted || snapshot.volume <= 0.0 {
        IconName::VolumeX
    } else if snapshot.volume < 50.0 {
        IconName::Volume1
    } else {
        IconName::Volume2
    };
    let repeat_icon = match snapshot.repeat_mode {
        RepeatMode::Off => IconName::RepeatOff,
        RepeatMode::RepeatAll => IconName::Repeat,
        RepeatMode::RepeatOne => IconName::Repeat1,
        RepeatMode::Shuffle => IconName::Shuffle,
    };
    let has_subtitle = snapshot.active_subtitle_track.is_some()
        || snapshot.active_secondary_subtitle_track.is_some();
    let speed_label = format_speed(snapshot.speed);

    let seek_wrap = {
        let mut wrapper = div().id("seek-wrap").relative().flex_1().min_w(px(120.));
        if duration > 0.0 {
            if let (Some(a), Some(b)) = (snapshot.ab_loop_a, snapshot.ab_loop_b) {
                let start = (a / duration).clamp(0.0, 1.0) as f32;
                let end = (b / duration).clamp(0.0, 1.0) as f32;
                if end > start {
                    wrapper = wrapper.child(
                        div()
                            .absolute()
                            .left(relative(start))
                            .w(relative(end - start))
                            .top(px(9.))
                            .h(px(6.))
                            .rounded_full()
                            .bg(palette.accent_soft_bg),
                    );
                }
            } else if let Some(a) = snapshot.ab_loop_a {
                let position = (a / duration).clamp(0.0, 1.0) as f32;
                wrapper = wrapper.child(
                    div()
                        .absolute()
                        .left(relative(position))
                        .top(px(5.))
                        .h(px(14.))
                        .w(px(2.))
                        .bg(palette.accent),
                );
            }
        }
        wrapper = wrapper.child(
            Slider::new(&view.seek_slider)
                .w_full()
                .tab_stop(false)
                .accessibility_label(i18n::translate(locale, Key::Seek)),
        );
        if duration > 0.0 {
            for chapter in snapshot
                .chapters
                .iter()
                .filter(|chapter| chapter.start_secs > 0.0 && chapter.start_secs < duration)
            {
                let fraction = (chapter.start_secs / duration).clamp(0.0, 1.0) as f32;
                wrapper = wrapper.child(
                    div()
                        .absolute()
                        .left(relative(fraction))
                        .top(px(5.))
                        .h(px(14.))
                        .w(px(1.5))
                        .bg(hsla(0.0, 0.0, 1.0, 0.45)),
                );
            }
            for bookmark in snapshot.bookmarks.iter().filter(|bookmark| {
                bookmark.position_secs >= 0.0 && bookmark.position_secs <= duration
            }) {
                let fraction = (bookmark.position_secs / duration).clamp(0.0, 1.0) as f32;
                wrapper = wrapper.child(
                    div()
                        .absolute()
                        .left(relative(fraction))
                        .top(px(2.))
                        .h(px(18.))
                        .w(px(2.5))
                        .rounded_full()
                        .bg(BOOKMARK_COLOR),
                );
            }
        }
        if let Some(preview) = render_seek_preview(view, snapshot, palette) {
            wrapper = wrapper.child(preview);
        }
        let bounds_cell = view.seek_bar_bounds.clone();
        wrapper = wrapper.child(
            gpui::canvas(
                move |bounds, _window, _cx| {
                    bounds_cell.set(bounds);
                },
                |_bounds, (), _window, _cx| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0(),
        );
        let move_bounds = view.seek_bar_bounds.clone();
        wrapper = wrapper
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                if *hovered {
                    this.show_controls(cx);
                } else {
                    this.clear_seek_hover(window, cx);
                }
            }))
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    let bounds = move_bounds.get();
                    let width = bounds.size.width.as_f32();
                    if width > 0.0 {
                        let fraction = ((event.position.x.as_f32() - bounds.origin.x.as_f32())
                            / width)
                            .clamp(0.0, 1.0);
                        this.update_seek_hover(fraction, window, cx);
                    }
                }),
            );
        wrapper
    };

    let seek_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .w_full()
        .child(
            div()
                .w(px(48.))
                .flex_shrink_0()
                .text_size(px(11.5))
                .text_color(TEXT)
                .child(time_now),
        )
        .child(seek_wrap)
        .child(
            div()
                .w(px(48.))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(time_total),
        );

    let paused_on_video = snapshot.status == PlaybackStatus::Paused
        && snapshot.has_video
        && snapshot.source.is_some();
    let mut transport = div().flex().flex_row().items_center().gap(px(4.));
    if paused_on_video {
        transport = transport.child(
            compact_icon_button("hud-step-back", IconName::StepBack, palette).on_click(
                cx.listener(|this, _, _, cx| {
                    let events = this.controller.frame_step_backward();
                    this.apply_and_show(events, cx);
                }),
            ),
        );
    }
    transport = transport.child(
        icon_button(
            "hud-play",
            if playing {
                IconName::Pause
            } else {
                IconName::Play
            },
            false,
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            let events = this.controller.toggle_pause();
            this.apply_and_show(events, cx);
        })),
    );
    if paused_on_video {
        transport = transport.child(
            compact_icon_button("hud-step-forward", IconName::StepForward, palette).on_click(
                cx.listener(|this, _, _, cx| {
                    let events = this.controller.frame_step_forward();
                    this.apply_and_show(events, cx);
                }),
            ),
        );
    }
    transport = transport
        .child(
            icon_button("hud-prev", IconName::SkipBack, false, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.previous_track();
                    this.apply_and_show(events, cx);
                },
            )),
        )
        .child(
            icon_button("hud-next", IconName::SkipForward, false, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.next_track();
                    this.apply_and_show(events, cx);
                },
            )),
        );

    let ab_active = snapshot.ab_loop_a.is_some() || snapshot.ab_loop_b.is_some();
    let video_loaded = snapshot.has_video && snapshot.source.is_some();
    let mut extras = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.))
        .child(
            icon_button("hud-mute", mute_icon, snapshot.muted, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.toggle_mute();
                    this.apply_and_show(events, cx);
                },
            )),
        )
        .child(
            div().w(px(84.)).child(
                Slider::new(&view.volume_slider)
                    .w_full()
                    .tab_stop(false)
                    .accessibility_label(i18n::translate(locale, Key::Volume)),
            ),
        )
        .child(div().w(px(4.)))
        .child(
            text_button(
                "hud-speed",
                speed_label,
                view.open_menu == Some(MenuKind::Speed),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Speed, cx))),
        )
        .child(
            icon_button(
                "hud-audio",
                IconName::AudioLines,
                view.open_menu == Some(MenuKind::Audio),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Audio, cx))),
        )
        .child(
            icon_button(
                "hud-video",
                IconName::SlidersHorizontal,
                view.open_menu == Some(MenuKind::Video),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Video, cx))),
        )
        .child(
            icon_button(
                "hud-subtitles",
                IconName::Captions,
                view.open_menu == Some(MenuKind::Subtitles) || has_subtitle,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Subtitles, cx))),
        );
    if !snapshot.chapters.is_empty() {
        extras = extras.child(
            icon_button(
                "hud-chapters",
                IconName::ListOrdered,
                view.open_menu == Some(MenuKind::Chapters),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Chapters, cx))),
        );
    }
    extras = extras.child(
        icon_button(
            "hud-bookmarks",
            IconName::Bookmark,
            view.open_menu == Some(MenuKind::Bookmarks) || !snapshot.bookmarks.is_empty(),
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Bookmarks, cx))),
    );
    if video_loaded {
        extras = extras.child(
            icon_button("hud-screenshot", IconName::Camera, false, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.take_screenshot(ScreenshotMode::Subtitles);
                    this.apply_and_show(events, cx);
                },
            )),
        );
    }
    if ab_active {
        extras = extras.child(
            text_button("hud-ab-loop", "A-B".to_string(), true, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.cycle_ab_loop();
                    this.apply_and_show(events, cx);
                },
            )),
        );
    }
    extras = extras
        .child(
            icon_button(
                "hud-sleep-timer",
                IconName::Timer,
                view.open_menu == Some(MenuKind::SleepTimer) || snapshot.sleep_timer.is_active(),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::SleepTimer, cx))),
        )
        .child(
            icon_button(
                "hud-repeat",
                repeat_icon,
                snapshot.repeat_mode != RepeatMode::Off,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let events = this.controller.cycle_repeat_mode();
                this.apply_and_show(events, cx);
            })),
        )
        .child(
            icon_button(
                "hud-sidebar",
                if view.sidebar_visible {
                    IconName::PanelRightClose
                } else {
                    IconName::PanelRightOpen
                },
                view.sidebar_visible,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
        );

    div()
        .id("hud-root")
        .absolute()
        .bottom_0()
        .left_0()
        .right_0()
        .px(px(14.))
        .pb(px(10.))
        .pt(px(48.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(hsla(0.0, 0.0, 0.0, 0.0), 0.0),
            linear_color_stop(hsla(0.0, 0.0, 0.0, 0.86), 1.0),
        ))
        .on_hover(cx.listener(|this, hovered: &bool, _, _cx| {
            this.hud_hovered = *hovered;
            if *hovered {
                this.last_mouse_activity = Instant::now();
            }
        }))
        .child(seek_row)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .gap(px(4.))
                .child(transport)
                .child(div().ml_auto())
                .child(extras),
        )
        .into_any_element()
}

fn menu_header(title: &str) -> AnyElement {
    div()
        .px(px(12.))
        .pt(px(7.))
        .pb(px(3.))
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(TEXT_MUTED)
        .child(title.to_uppercase())
        .into_any_element()
}

fn menu_row(
    id: impl Into<gpui::ElementId>,
    label: String,
    selected: bool,
    cx: &mut Context<PlayerView>,
    handler: impl Fn(&mut PlayerView, &mut Context<PlayerView>) + 'static,
    palette: UiPalette,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .mx(px(4.))
        .px(px(8.))
        .py(px(6.))
        .rounded_md()
        .cursor_pointer()
        .text_size(px(12.5))
        .text_color(if selected { palette.accent } else { TEXT })
        .when(selected, |el| el.bg(palette.accent_soft_bg))
        .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.10)))
        .child(
            div()
                .w(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .child(if selected {
                    IconName::Check.into_any_element()
                } else {
                    div().into_any_element()
                }),
        )
        .child(div().flex_1().min_w(px(0.)).truncate().child(label))
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            cx.stop_propagation();
            handler(this, cx);
        }))
        .into_any_element()
}

fn small_pill(id: impl Into<gpui::ElementId>, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(26.))
        .rounded_md()
        .bg(hsla(0.0, 0.0, 1.0, 0.10))
        .text_color(TEXT)
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.20)))
        .child(label)
}

fn eq_preset_label(locale: crate::i18n::Locale, preset: AudioEqPreset) -> &'static str {
    let key = match preset {
        AudioEqPreset::Flat => Key::EqFlat,
        AudioEqPreset::BassBoost => Key::EqBassBoost,
        AudioEqPreset::Vocal => Key::EqVocal,
        AudioEqPreset::Treble => Key::EqTreble,
        AudioEqPreset::Cinema => Key::EqCinema,
        AudioEqPreset::Rock => Key::EqRock,
        AudioEqPreset::Custom => Key::EqCustom,
    };
    i18n::translate(locale, key)
}

/// Render the currently open popup menu (speed / audio / subtitles), anchored
/// above the HUD.
pub fn render_menu(view: &PlayerView, cx: &mut Context<PlayerView>) -> Option<AnyElement> {
    let kind = view.open_menu?;
    let palette = palette(cx, &view.controller.config().appearance);
    let locale = view.locale;
    let snapshot = view.controller.snapshot().clone();
    let delay_step = view.controller.config().subtitles.delay_step;

    let mut rows: Vec<AnyElement> = Vec::new();
    match kind {
        MenuKind::Speed => {
            rows.push(menu_header(i18n::translate(locale, Key::PlaybackSpeed)));
            for (index, preset) in SPEED_PRESETS.iter().copied().enumerate() {
                let selected = (snapshot.speed - preset).abs() < 0.005;
                rows.push(menu_row(
                    ("speed-option", index),
                    format_speed(preset),
                    selected,
                    cx,
                    move |this, cx| {
                        this.open_menu = None;
                        let events = this.controller.set_speed(preset);
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }
        }
        MenuKind::Audio => {
            rows.push(menu_header(i18n::translate(locale, Key::AudioTrack)));
            let selected_off = snapshot.active_audio_track.is_none();
            rows.push(menu_row(
                "audio-off",
                i18n::translate(locale, Key::Off).to_string(),
                selected_off,
                cx,
                |this, cx| {
                    this.open_menu = None;
                    let events = this.controller.set_audio_track(None);
                    this.apply_and_show(events, cx);
                },
                palette,
            ));
            for (index, track) in snapshot.audio_tracks.iter().enumerate() {
                let id = track.id;
                let label = locale.fmt(
                    Key::TrackNumberPrefix,
                    &[&track.id.to_string(), &track.label()],
                );
                let selected = snapshot.active_audio_track == Some(id);
                rows.push(menu_row(
                    ("audio-track", index),
                    label,
                    selected,
                    cx,
                    move |this, cx| {
                        this.open_menu = None;
                        let events = this.controller.set_audio_track(Some(id));
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }

            rows.push(
                div()
                    .px(px(12.))
                    .pt(px(7.))
                    .pb(px(3.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(TEXT_MUTED)
                            .child(i18n::translate(locale, Key::AudioOutputDevice).to_uppercase()),
                    )
                    .child(
                        chip_button(
                            "audio-devices-refresh",
                            i18n::translate(locale, Key::Refresh),
                            false,
                            palette,
                        )
                        .h(px(20.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.refresh_audio_devices();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            if snapshot.audio_devices.is_empty() {
                let selected = snapshot.active_audio_device.is_empty()
                    || snapshot.active_audio_device == "auto";
                rows.push(menu_row(
                    "audio-device-auto",
                    i18n::translate(locale, Key::AudioDeviceAuto).to_string(),
                    selected,
                    cx,
                    |this, cx| {
                        let events = this.controller.set_audio_device("auto");
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            } else {
                for (index, device) in snapshot.audio_devices.iter().enumerate() {
                    let device_name = device.name.clone();
                    let label = if device.name == "auto" {
                        i18n::translate(locale, Key::AudioDeviceAuto).to_string()
                    } else if device.description.trim().is_empty() {
                        device.name.clone()
                    } else {
                        device.description.clone()
                    };
                    let selected = snapshot.active_audio_device == device.name
                        || (snapshot.active_audio_device.is_empty() && device.name == "auto");
                    rows.push(menu_row(
                        ("audio-device", index),
                        label,
                        selected,
                        cx,
                        move |this, cx| {
                            let events = this.controller.set_audio_device(device_name.clone());
                            this.apply_and_show(events, cx);
                        },
                        palette,
                    ));
                }
            }

            rows.push(menu_header(i18n::translate(
                locale,
                Key::AudioNormalization,
            )));
            let norm_chips = AudioNormalization::ALL
                .into_iter()
                .enumerate()
                .map(|(index, mode)| {
                    let selected = snapshot.audio_normalization == mode;
                    chip_button(
                        ("audio-norm", index),
                        i18n::audio_norm_label(locale, mode),
                        selected,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.set_audio_normalization(mode);
                        this.apply_and_show(events, cx);
                    }))
                })
                .collect::<Vec<_>>();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(norm_chips)
                    .into_any_element(),
            );

            rows.push(menu_header(i18n::translate(locale, Key::AudioDelay)));
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(6.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .rounded_md()
                    .bg(hsla(0.0, 0.0, 1.0, 0.06))
                    .text_size(px(12.))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .child(i18n::translate(locale, Key::AudioDelay)),
                    )
                    .child(small_pill("audio-delay-minus", "−").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_audio_delay(-AUDIO_DELAY_STEP_SECS);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        div()
                            .w(px(46.))
                            .flex()
                            .justify_center()
                            .text_size(px(11.5))
                            .text_color(palette.accent)
                            .child(format!("{:+.2}s", snapshot.audio_delay)),
                    )
                    .child(small_pill("audio-delay-plus", "+").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_audio_delay(AUDIO_DELAY_STEP_SECS);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        text_button(
                            "audio-delay-reset",
                            i18n::translate(locale, Key::Reset).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.reset_audio_delay();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );

            rows.push(menu_header(i18n::translate(locale, Key::AudioEqualizer)));
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(TEXT)
                    .child(div().flex_1().child(i18n::translate(locale, Key::Enable)))
                    .child(
                        Switch::new("audio-eq-enable")
                            .checked(snapshot.audio_eq.enabled)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                cx.stop_propagation();
                                let mut eq = this.controller.snapshot().audio_eq;
                                if eq.enabled == *checked {
                                    return;
                                }
                                eq.enabled = *checked;
                                let events = this.controller.set_audio_equalizer(eq);
                                this.apply_and_show(events, cx);
                            })),
                    )
                    .into_any_element(),
            );
            let preset_chips = AudioEqPreset::ALL
                .iter()
                .copied()
                .enumerate()
                .map(|(index, preset)| {
                    let selected = snapshot.audio_eq.preset == preset;
                    chip_button(
                        ("audio-eq-preset", index),
                        eq_preset_label(locale, preset),
                        selected,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.set_audio_eq_preset(preset);
                        this.apply_and_show(events, cx);
                    }))
                })
                .collect::<Vec<_>>();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(preset_chips)
                    .into_any_element(),
            );
            for (band, freq) in EQ_BAND_FREQS.iter().copied().enumerate() {
                let gain = snapshot.audio_eq.bands[band];
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(3.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .rounded_md()
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(div().flex_1().child(format!("{} Hz", freq as u32)))
                        .child(small_pill(("audio-eq-band-minus", band), "−").on_click(
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                let events = this.controller.adjust_audio_eq_band(band, -1.0);
                                this.apply_and_show(events, cx);
                            }),
                        ))
                        .child(
                            div()
                                .w(px(52.))
                                .flex()
                                .justify_center()
                                .text_color(palette.accent)
                                .child(format!("{gain:+.1} dB")),
                        )
                        .child(
                            small_pill(("audio-eq-band-plus", band), "+").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let events = this.controller.adjust_audio_eq_band(band, 1.0);
                                    this.apply_and_show(events, cx);
                                },
                            )),
                        )
                        .into_any_element(),
                );
            }
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(2.))
                    .flex()
                    .flex_row()
                    .justify_end()
                    .child(
                        text_button(
                            "audio-eq-reset",
                            i18n::translate(locale, Key::ResetEqualizer).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.reset_audio_equalizer();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
        }
        MenuKind::Subtitles => {
            rows.push(menu_header(i18n::translate(locale, Key::PrimarySubtitle)));
            let primary = snapshot.active_subtitle_track;
            let secondary = snapshot.active_secondary_subtitle_track;
            rows.push(menu_row(
                "sub-off",
                i18n::translate(locale, Key::Off).to_string(),
                primary.is_none(),
                cx,
                |this, cx| {
                    let events = this.controller.set_subtitle_track(None);
                    this.apply_and_show(events, cx);
                },
                palette,
            ));
            for (index, track) in snapshot.subtitle_tracks.iter().enumerate() {
                let id = track.id;
                let label = locale.fmt(
                    Key::TrackNumberPrefix,
                    &[&track.id.to_string(), &track.label()],
                );
                rows.push(menu_row(
                    ("sub-track", index),
                    label,
                    primary == Some(id),
                    cx,
                    move |this, cx| {
                        let events = this.controller.set_subtitle_track(Some(id));
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }

            rows.push(menu_header(i18n::translate(locale, Key::SecondarySubtitle)));
            rows.push(menu_row(
                "sub2-off",
                i18n::translate(locale, Key::Off).to_string(),
                secondary.is_none(),
                cx,
                |this, cx| {
                    let events = this.controller.set_secondary_subtitle_track(None);
                    this.apply_and_show(events, cx);
                },
                palette,
            ));
            for (index, track) in snapshot
                .subtitle_tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| Some(track.id) != primary)
            {
                let id = track.id;
                let label = locale.fmt(
                    Key::TrackNumberPrefix,
                    &[&track.id.to_string(), &track.label()],
                );
                rows.push(menu_row(
                    ("sub2-track", index),
                    label,
                    secondary == Some(id),
                    cx,
                    move |this, cx| {
                        let events = this.controller.set_secondary_subtitle_track(Some(id));
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }

            // Subtitle delay adjustment row.
            rows.push(
                div()
                    .mx(px(4.))
                    .mt(px(4.))
                    .px(px(8.))
                    .py(px(6.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .rounded_md()
                    .bg(hsla(0.0, 0.0, 1.0, 0.06))
                    .text_size(px(12.))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .child(i18n::translate(locale, Key::SubtitleDelay)),
                    )
                    .child(small_pill("sub-delay-minus", "−").on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_subtitle_delay(-delay_step);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        div()
                            .w(px(48.))
                            .flex()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(palette.accent)
                            .child(format!("{:+.1}s", snapshot.subtitle_delay)),
                    )
                    .child(small_pill("sub-delay-plus", "+").on_click(cx.listener(
                        move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_subtitle_delay(delay_step);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .into_any_element(),
            );

            // Live subtitle scale row.
            rows.push(
                div()
                    .mx(px(4.))
                    .mt(px(2.))
                    .px(px(8.))
                    .py(px(5.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.))
                    .rounded_md()
                    .bg(hsla(0.0, 0.0, 1.0, 0.06))
                    .text_size(px(11.5))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .child(i18n::translate(locale, Key::SubtitleScale)),
                    )
                    .child(small_pill("sub-scale-minus", "−").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_subtitle_scale(-0.1);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        div()
                            .w(px(40.))
                            .flex()
                            .justify_center()
                            .text_color(palette.accent)
                            .child(format!("{:.0}%", snapshot.subtitle_scale * 100.0)),
                    )
                    .child(small_pill("sub-scale-plus", "+").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_subtitle_scale(0.1);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        chip_button(
                            "sub-scale-reset",
                            i18n::translate(locale, Key::Reset),
                            (snapshot.subtitle_scale - 1.0).abs() > 0.01,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.reset_subtitle_scale();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );

            // Live subtitle vertical position row.
            rows.push(
                div()
                    .mx(px(4.))
                    .mt(px(2.))
                    .px(px(8.))
                    .py(px(5.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.))
                    .rounded_md()
                    .bg(hsla(0.0, 0.0, 1.0, 0.06))
                    .text_size(px(11.5))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .child(i18n::translate(locale, Key::SubtitlePosition)),
                    )
                    .child(
                        small_pill("sub-pos-up", "↑").on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_subtitle_pos(-5);
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(
                        div()
                            .w(px(40.))
                            .flex()
                            .justify_center()
                            .text_color(palette.accent)
                            .child(format!("{}%", snapshot.subtitle_pos)),
                    )
                    .child(small_pill("sub-pos-down", "↓").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_subtitle_pos(5);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        chip_button(
                            "sub-pos-reset",
                            i18n::translate(locale, Key::Reset),
                            snapshot.subtitle_pos != 100,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.reset_subtitle_pos();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );

            // Load external subtitle file.
            rows.push(menu_row(
                "sub-load-external",
                i18n::translate(locale, Key::LoadExternalSubtitle).to_string(),
                false,
                cx,
                |this, cx| {
                    this.open_menu = None;
                    this.load_subtitle_dialog(cx);
                },
                palette,
            ));
        }
        MenuKind::Chapters => {
            rows.push(menu_header(i18n::translate(locale, Key::Chapters)));
            let current = snapshot.active_chapter_index();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        text_button(
                            "chapters-prev",
                            i18n::translate(locale, Key::Prev).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.previous_chapter();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_center()
                            .text_size(px(11.5))
                            .text_color(TEXT_MUTED)
                            .child(match current {
                                Some(index) => locale.fmt(
                                    Key::ChapterPosition,
                                    &[
                                        &(index + 1).to_string(),
                                        &snapshot.chapters.len().to_string(),
                                    ],
                                ),
                                None => locale.fmt(
                                    Key::ChapterUnknownPosition,
                                    &[&snapshot.chapters.len().to_string()],
                                ),
                            }),
                    )
                    .child(
                        text_button(
                            "chapters-next",
                            i18n::translate(locale, Key::Next).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.next_chapter();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            if snapshot.chapters.is_empty() {
                rows.push(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::NoChapters))
                        .into_any_element(),
                );
            }
            for (index, chapter) in snapshot.chapters.iter().enumerate() {
                let title = chapter.title.trim();
                let label = if title.is_empty() {
                    format_duration(chapter.start_secs)
                } else {
                    format!("{} · {}", format_duration(chapter.start_secs), title)
                };
                rows.push(menu_row(
                    ("chapter-option", index),
                    label,
                    current == Some(index),
                    cx,
                    move |this, cx| {
                        this.open_menu = None;
                        let events = this.controller.jump_to_chapter(index);
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }
        }
        MenuKind::Bookmarks => {
            rows.push(menu_header(i18n::translate(locale, Key::Bookmarks)));
            let add_shortcut = view
                .controller
                .config()
                .keybinding("add_bookmark")
                .unwrap_or("ctrl-d")
                .to_uppercase();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(4.))
                    .py(px(2.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        text_button(
                            "bookmarks-add",
                            i18n::translate(locale, Key::AddBookmarkAtCurrent).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.add_bookmark(None);
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .pr(px(6.))
                            .text_size(px(10.))
                            .text_color(TEXT_MUTED)
                            .child(add_shortcut),
                    )
                    .into_any_element(),
            );
            if snapshot.bookmarks.is_empty() {
                rows.push(
                    div()
                        .px(px(12.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .text_color(TEXT_MUTED)
                        .child(i18n::translate(locale, Key::NoBookmarks))
                        .into_any_element(),
                );
            } else {
                for (index, bookmark) in snapshot.bookmarks.iter().enumerate() {
                    let id = bookmark.id;
                    let position = bookmark.position_secs;
                    let label = if bookmark.label.trim().is_empty() {
                        locale.fmt(Key::BookmarkAt, &[&format_duration(position)])
                    } else {
                        bookmark.label.clone()
                    };
                    let rename_label = bookmark.label.clone();
                    rows.push(
                        div()
                            .id(("bookmark-row", index))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .mx(px(4.))
                            .px(px(8.))
                            .py(px(5.))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.10)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                cx.stop_propagation();
                                this.open_menu = None;
                                let events = this.controller.jump_to_bookmark(id);
                                this.apply_and_show(events, cx);
                            }))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded_md()
                                    .bg(hsla(0.11, 0.9, 0.55, 0.18))
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(BOOKMARK_COLOR)
                                    .child(format_duration(position)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(TEXT)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .id(("bookmark-rename", index))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(24.))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .text_color(TEXT)
                                    .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.16)))
                                    .child(IconName::PencilLine)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.open_bookmark_label_modal(
                                                id,
                                                rename_label.clone(),
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .id(("bookmark-delete", index))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(24.))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_size(px(13.))
                                    .text_color(TEXT_MUTED)
                                    .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.16)))
                                    .child(IconName::Trash)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
                                            cx.stop_propagation();
                                            let events = this.controller.delete_bookmark(id);
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        MenuKind::Video => {
            let transform = snapshot.video_transform;
            let adjustments = snapshot.video_adjustments;
            let geometry_modified = !transform.is_default();

            rows.push(menu_header(i18n::translate(locale, Key::Geometry)));
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(TEXT)
                    .child(div().flex_1().child(i18n::translate(locale, Key::Rotate)))
                    .child(
                        text_button(
                            "video-rotate",
                            transform.rotation.label().to_string(),
                            transform.rotation.degrees() != 0,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.rotate_video();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(2.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .text_color(TEXT)
                            .child(i18n::translate(locale, Key::Flip)),
                    )
                    .child(
                        text_button(
                            "video-flip-h",
                            i18n::translate(locale, Key::FlipH).into(),
                            transform.flip_h,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.toggle_flip_horizontal();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(
                        text_button(
                            "video-flip-v",
                            i18n::translate(locale, Key::FlipV).into(),
                            transform.flip_v,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.toggle_flip_vertical();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            rows.push(menu_header(i18n::translate(locale, Key::AspectRatio)));
            let aspect_chips = AspectRatio::ALL
                .iter()
                .copied()
                .enumerate()
                .map(|(index, aspect)| {
                    let active = transform.aspect == aspect;
                    chip_button(("video-aspect", index), aspect.label(), active, palette).on_click(
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.set_aspect_ratio(aspect);
                            this.apply_and_show(events, cx);
                        }),
                    )
                })
                .collect::<Vec<_>>();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(aspect_chips)
                    .into_any_element(),
            );
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(3.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(11.5))
                    .text_color(TEXT)
                    .child(div().flex_1().child(i18n::translate(locale, Key::Zoom)))
                    .child(small_pill("video-zoom-minus", "−").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_video_zoom(-VIDEO_ZOOM_STEP);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        div()
                            .w(px(42.))
                            .flex()
                            .justify_center()
                            .text_color(palette.accent)
                            .child(format!("{}%", transform.zoom_percent())),
                    )
                    .child(small_pill("video-zoom-plus", "+").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_video_zoom(VIDEO_ZOOM_STEP);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        chip_button(
                            "video-zoom-reset",
                            i18n::translate(locale, Key::Reset),
                            transform.zoom.abs() > 1e-6,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.reset_video_zoom();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            let pan_modified = transform.pan_x.abs() > 1e-6 || transform.pan_y.abs() > 1e-6;
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(3.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(11.5))
                    .text_color(TEXT)
                    .child(div().flex_1().child(i18n::translate(locale, Key::Pan)))
                    .child(small_pill("video-pan-left", "←").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_video_pan(-VIDEO_PAN_STEP, 0.0);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(small_pill("video-pan-up", "↑").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_video_pan(0.0, -VIDEO_PAN_STEP);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(small_pill("video-pan-down", "↓").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_video_pan(0.0, VIDEO_PAN_STEP);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(small_pill("video-pan-right", "→").on_click(cx.listener(
                        |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.adjust_video_pan(VIDEO_PAN_STEP, 0.0);
                            this.apply_and_show(events, cx);
                        },
                    )))
                    .child(
                        chip_button(
                            "video-pan-center",
                            i18n::translate(locale, Key::Center),
                            pan_modified,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.reset_video_pan();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(2.))
                    .flex()
                    .flex_row()
                    .justify_end()
                    .child(
                        text_button(
                            "video-transform-reset",
                            i18n::translate(locale, Key::ResetGeometry).into(),
                            geometry_modified,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.reset_video_transform();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );

            rows.push(menu_header(i18n::translate(locale, Key::Processing)));
            let deint_chips = DeinterlaceMode::ALL
                .into_iter()
                .enumerate()
                .map(|(index, mode)| {
                    let active = snapshot.deinterlace == mode;
                    chip_button(
                        ("video-deinterlace", index),
                        i18n::deinterlace_label(locale, mode),
                        active,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.set_deinterlace(mode);
                        this.apply_and_show(events, cx);
                    }))
                })
                .collect::<Vec<_>>();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(3.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(TEXT)
                    .child(div().child(i18n::translate(locale, Key::Deinterlace)))
                    .child(div().flex().flex_row().gap(px(4.)).children(deint_chips))
                    .into_any_element(),
            );
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pt(px(2.))
                    .text_size(px(11.))
                    .text_color(TEXT_MUTED)
                    .child(i18n::translate(locale, Key::HdrToneMapping))
                    .into_any_element(),
            );
            let tone_chips = ToneMappingMode::ALL
                .into_iter()
                .enumerate()
                .map(|(index, mode)| {
                    let active = snapshot.tone_mapping == mode;
                    chip_button(
                        ("video-tone-mapping", index),
                        i18n::tone_mapping_label(locale, mode),
                        active,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.set_tone_mapping(mode);
                        this.apply_and_show(events, cx);
                    }))
                })
                .collect::<Vec<_>>();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(tone_chips)
                    .into_any_element(),
            );

            rows.push(menu_header(i18n::translate(locale, Key::Color)));
            let color_fields = [
                (
                    i18n::translate(locale, Key::Brightness),
                    adjustments.brightness,
                ),
                (i18n::translate(locale, Key::Contrast), adjustments.contrast),
                (
                    i18n::translate(locale, Key::Saturation),
                    adjustments.saturation,
                ),
                (i18n::translate(locale, Key::Gamma), adjustments.gamma),
                (i18n::translate(locale, Key::Hue), adjustments.hue),
            ];
            for (index, (label, value)) in color_fields.into_iter().enumerate() {
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(3.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .rounded_md()
                        .text_size(px(11.5))
                        .text_color(TEXT)
                        .child(div().flex_1().child(label))
                        .child(
                            small_pill(("video-color-minus", index), "−").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let events = match index {
                                        0 => this.controller.adjust_video_brightness(-5.0),
                                        1 => this.controller.adjust_video_contrast(-5.0),
                                        2 => this.controller.adjust_video_saturation(-5.0),
                                        3 => this.controller.adjust_video_gamma(-5.0),
                                        _ => this.controller.adjust_video_hue(-5.0),
                                    };
                                    this.apply_and_show(events, cx);
                                },
                            )),
                        )
                        .child(
                            div()
                                .w(px(42.))
                                .flex()
                                .justify_center()
                                .text_color(palette.accent)
                                .child(format!("{value:+.0}")),
                        )
                        .child(
                            small_pill(("video-color-plus", index), "+").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    let events = match index {
                                        0 => this.controller.adjust_video_brightness(5.0),
                                        1 => this.controller.adjust_video_contrast(5.0),
                                        2 => this.controller.adjust_video_saturation(5.0),
                                        3 => this.controller.adjust_video_gamma(5.0),
                                        _ => this.controller.adjust_video_hue(5.0),
                                    };
                                    this.apply_and_show(events, cx);
                                },
                            )),
                        )
                        .into_any_element(),
                );
            }
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(2.))
                    .flex()
                    .flex_row()
                    .justify_end()
                    .child(
                        text_button(
                            "video-color-reset",
                            i18n::translate(locale, Key::ResetColor).into(),
                            !adjustments.is_default(),
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.reset_video_adjustments();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );

            rows.push(menu_header(i18n::translate(locale, Key::PlaybackTools)));
            let ab_state = match (snapshot.ab_loop_a, snapshot.ab_loop_b) {
                (Some(a), Some(b)) => {
                    format!("{} – {}", format_duration(a), format_duration(b))
                }
                (Some(a), None) => format!("A {}", format_duration(a)),
                _ => i18n::translate(locale, Key::Off).to_string(),
            };
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .child(locale.fmt(Key::ABLoopState, &[&ab_state])),
                    )
                    .child(
                        text_button(
                            "video-ab-cycle",
                            i18n::translate(locale, Key::Cycle).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.cycle_ab_loop();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(
                        text_button(
                            "video-ab-clear",
                            i18n::translate(locale, Key::Clear).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.clear_ab_loop();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .child(i18n::translate(locale, Key::FrameStep)),
                    )
                    .child(
                        text_button(
                            "video-frame-back",
                            i18n::translate(locale, Key::BackOneFrame).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.frame_step_backward();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(
                        text_button(
                            "video-frame-forward",
                            i18n::translate(locale, Key::ForwardOneFrame).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.frame_step_forward();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(TEXT)
                    .child(
                        div()
                            .flex_1()
                            .child(i18n::translate(locale, Key::Screenshot)),
                    )
                    .child(
                        text_button(
                            "video-shot-subtitles",
                            i18n::translate(locale, Key::WithSubs).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.take_screenshot(ScreenshotMode::Subtitles);
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(
                        text_button(
                            "video-shot-video",
                            i18n::translate(locale, Key::VideoOnly).into(),
                            false,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.take_screenshot(ScreenshotMode::Video);
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .into_any_element(),
            );
        }
        MenuKind::HwDec => {
            rows.push(menu_header(i18n::translate(locale, Key::HardwareDecoding)));
            for (index, mode) in HwDecMode::ALL.into_iter().enumerate() {
                let selected = snapshot.hwdec_requested == mode;
                let label = match mode {
                    HwDecMode::AutoSafe => i18n::translate(locale, Key::AutoSafe),
                    HwDecMode::VaApi => i18n::translate(locale, Key::VaApi),
                    HwDecMode::NvDec => i18n::translate(locale, Key::NvDec),
                    HwDecMode::Vulkan => i18n::translate(locale, Key::VulkanVideo),
                    HwDecMode::Off => i18n::translate(locale, Key::Software),
                };
                rows.push(menu_row(
                    ("hwdec-option", index),
                    label.to_string(),
                    selected,
                    cx,
                    move |this, cx| {
                        this.open_menu = None;
                        let events = this.controller.set_hwdec(mode);
                        this.apply_and_show(events, cx);
                    },
                    palette,
                ));
            }
        }
        MenuKind::SleepTimer => {
            rows.push(menu_header(i18n::translate(locale, Key::SleepTimer)));
            let timer = snapshot.sleep_timer;
            if timer.is_active() {
                let status_text = match timer.mode {
                    SleepTimerMode::Duration { remaining_secs } => locale.fmt(
                        Key::SleepTimerRemaining,
                        &[&format_duration(remaining_secs as f64)],
                    ),
                    SleepTimerMode::EndOfFile => {
                        i18n::translate(locale, Key::SleepTimerEndOfFileActive).to_string()
                    }
                    SleepTimerMode::Off => String::new(),
                };
                rows.push(
                    div()
                        .mx(px(4.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded_md()
                        .bg(hsla(0.11, 0.9, 0.52, 0.14))
                        .border_1()
                        .border_color(hsla(0.11, 0.95, 0.60, 0.35))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(BOOKMARK_COLOR)
                                .child(status_text),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.))
                                .child(
                                    chip_button(
                                        "sleep-extend-15",
                                        i18n::translate(locale, Key::SleepTimerExtend15),
                                        false,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let events =
                                                this.controller.extend_sleep_timer(15 * 60);
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                                )
                                .child(
                                    chip_button(
                                        "sleep-cancel",
                                        i18n::translate(locale, Key::Cancel),
                                        false,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let events = this.controller.cancel_sleep_timer();
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                                ),
                        )
                        .into_any_element(),
                );
            }

            let preset_minutes: &[u64] = &[15, 30, 45, 60, 90, 120];
            let mut preset_chips = preset_minutes
                .iter()
                .copied()
                .enumerate()
                .map(|(index, mins)| {
                    let secs = mins * 60;
                    let active = matches!(
                        timer.mode,
                        SleepTimerMode::Duration { remaining_secs }
                            if remaining_secs > secs.saturating_sub(60) && remaining_secs <= secs
                    );
                    let action = timer.action;
                    chip_button(
                        ("sleep-preset", index),
                        locale.fmt(Key::SleepTimerPresetMin, &[&mins.to_string()]),
                        active,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.set_sleep_timer(
                            SleepTimerMode::Duration {
                                remaining_secs: secs,
                            },
                            action,
                        );
                        this.apply_and_show(events, cx);
                    }))
                })
                .collect::<Vec<_>>();
            let eof_action = timer.action;
            preset_chips.push(
                chip_button(
                    "sleep-preset-eof",
                    i18n::translate(locale, Key::SleepTimerEof),
                    timer.mode == SleepTimerMode::EndOfFile,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let events = this
                        .controller
                        .set_sleep_timer(SleepTimerMode::EndOfFile, eof_action);
                    this.apply_and_show(events, cx);
                })),
            );
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .py(px(4.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.))
                    .children(preset_chips)
                    .into_any_element(),
            );

            rows.push(menu_header(i18n::translate(locale, Key::SleepTimerAction)));
            let current_mode = timer.mode;
            let action_chips = [
                (SleepTimerAction::Pause, Key::SleepTimerPause),
                (SleepTimerAction::Quit, Key::SleepTimerQuit),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (action, key))| {
                let active = timer.action == action;
                chip_button(
                    ("sleep-action", index),
                    i18n::translate(locale, key),
                    active,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let events = this.controller.set_sleep_timer(current_mode, action);
                    this.apply_and_show(events, cx);
                }))
            })
            .collect::<Vec<_>>();
            rows.push(
                div()
                    .mx(px(4.))
                    .px(px(8.))
                    .pb(px(6.))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(5.))
                    .children(action_chips)
                    .into_any_element(),
            );
        }
    }

    let panel = div()
        .absolute()
        .bottom(px(104.))
        .right(px(14.))
        .w(px(292.))
        .max_h(px(430.))
        .flex()
        .flex_col()
        .py(px(4.))
        .rounded_xl()
        .bg(palette.menu_bg)
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.14))
        .shadow_2xl()
        .child(
            div()
                .id("menu-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(1.))
                .children(rows),
        );
    Some(panel.into_any_element())
}
