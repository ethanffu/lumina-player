use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, FontWeight, IntoElement, MouseMoveEvent, ParentElement, StatefulInteractiveElement,
    Styled, div, hsla, linear_color_stop, linear_gradient, px, relative, rgba,
};
use gpui_component::slider::Slider;
use gpui_kit_assets::IconName;
use lumina_core::{
    BackendFeature, Bookmark, PlaybackStatus, PlayerSnapshot, RepeatMode, ScreenshotMode,
    format_duration, format_speed,
};

use super::{
    BOOKMARK_COLOR, TEXT, TEXT_MUTED, compact_icon_button, icon_button, tabular_figures,
    text_button, tooltip_text, with_tooltip,
};
use crate::capabilities;
use crate::i18n::{self, Key, Locale};
use crate::player::{MenuKind, PlayerView};
use crate::theme::{UiPalette, palette};

/// Map an absolute media timestamp onto the active track's relative timeline.
fn track_marker_fraction(snapshot: &PlayerSnapshot, absolute_secs: f64) -> Option<f32> {
    if !absolute_secs.is_finite() {
        return None;
    }
    let duration = snapshot.display_duration();
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let track_start = snapshot.track_range_start.unwrap_or(0.0);
    let relative = absolute_secs - track_start;
    if relative < 0.0 || relative > duration {
        return None;
    }
    Some((relative / duration).clamp(0.0, 1.0) as f32)
}

/// Chapter active at a track-relative position, matching absolute chapter
/// timestamps against the active track range.
fn preview_chapter_title(
    snapshot: &PlayerSnapshot,
    relative_position: f64,
    locale: Locale,
) -> Option<String> {
    let track_start = snapshot.track_range_start.unwrap_or(0.0);
    snapshot
        .chapters
        .iter()
        .rposition(|chapter| {
            let relative = chapter.start_secs - track_start;
            relative >= 0.0 && relative <= relative_position + 1e-3
        })
        .and_then(|index| snapshot.chapters.get(index))
        .map(|chapter| i18n::chapter_label(locale, chapter))
        .filter(|label| !label.trim().is_empty())
}

/// Closest bookmark to a track-relative preview position, returning the
/// bookmark and its track-relative timestamp.
fn nearest_bookmark_relative(
    snapshot: &PlayerSnapshot,
    relative_position: f64,
) -> Option<(&Bookmark, f64)> {
    let duration = snapshot.display_duration();
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let tolerance = (duration * 0.015).max(2.0);
    let track_start = snapshot.track_range_start.unwrap_or(0.0);
    snapshot
        .bookmarks
        .iter()
        .filter_map(|bookmark| {
            let relative = bookmark.position_secs - track_start;
            if relative < 0.0 || relative > duration {
                return None;
            }
            let distance = (relative - relative_position).abs();
            (distance <= tolerance).then_some((bookmark, relative, distance))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(bookmark, relative, _)| (bookmark, relative))
}

fn preview_bookmark_label(bookmark: &Bookmark, relative_position_secs: f64) -> String {
    let label = bookmark.label.trim();
    if label.is_empty() {
        format_duration(relative_position_secs)
    } else {
        label.to_string()
    }
}

fn render_seek_preview(
    view: &PlayerView,
    snapshot: &lumina_core::PlayerSnapshot,
    palette: UiPalette,
) -> Option<AnyElement> {
    let hover = view.seek_hover?;
    let duration = snapshot.display_duration();
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let position = hover.position_secs.clamp(0.0, duration);
    let chapter_title = preview_chapter_title(snapshot, position, view.locale);
    let bookmark_label = nearest_bookmark_relative(snapshot, position)
        .map(|(bookmark, relative)| preview_bookmark_label(bookmark, relative));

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

/// Format the remaining playback time as `-M:SS` or `-H:MM:SS`.
pub(crate) fn format_remaining_time(position_secs: f64, duration_secs: f64) -> String {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return format_duration(duration_secs);
    }
    let position = if position_secs.is_finite() {
        position_secs.clamp(0.0, duration_secs)
    } else {
        0.0
    };
    let remaining = (duration_secs - position).floor().max(0.0) as u64;
    let hours = remaining / 3600;
    let minutes = (remaining % 3600) / 60;
    let seconds = remaining % 60;
    // Keep the `H:MM:SS` shape when the total duration is at least an hour so
    // the total and remaining labels stay aligned and never clip.
    if duration_secs >= 3600.0 {
        format!("-{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("-{minutes}:{seconds:02}")
    }
}

/// Right-hand seek-bar label: total duration or remaining time.
pub(crate) fn seek_time_label(
    position_secs: f64,
    duration_secs: f64,
    show_remaining: bool,
) -> String {
    if show_remaining {
        format_remaining_time(position_secs, duration_secs)
    } else {
        format_duration(duration_secs)
    }
}

/// Bottom auto-hiding HUD: seek slider with live time labels and transport /
fn clean_metadata_text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// Compact now-playing metadata line for radio streams and tagged media.
fn hud_metadata_summary(snapshot: &PlayerSnapshot) -> Option<String> {
    let title = clean_metadata_text(Some(&snapshot.title));
    let metadata = snapshot.metadata.as_ref();
    let artist = clean_metadata_text(metadata.and_then(|meta| meta.artist.as_deref()));
    let album = clean_metadata_text(metadata.and_then(|meta| meta.album.as_deref()));
    let mut parts = Vec::new();
    if let Some(title) = title {
        parts.push(title);
    }
    if let Some(artist) = artist {
        parts.push(artist);
    }
    if let Some(album) = album {
        parts.push(album);
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// volume / speed / track / subtitle / repeat / sidebar buttons.
pub fn render_hud(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let snapshot = view.controller.snapshot();
    let palette = palette(cx, &view.controller.config().appearance);
    let locale = view.locale;
    let config = view.controller.config().clone();
    let resolved_bindings = config.resolved_keybindings();
    let playing = matches!(
        snapshot.status,
        PlaybackStatus::Playing | PlaybackStatus::Loading
    );
    let displayed = view.displayed_position();
    let duration = snapshot.display_duration();
    let track_start = snapshot.track_range_start.unwrap_or(0.0);
    let show_remaining = config.appearance.show_remaining_time;
    let time_now = format_duration(displayed);
    let time_total = seek_time_label(displayed, duration, show_remaining);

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
                let start = ((a - track_start) / duration).clamp(0.0, 1.0) as f32;
                let end = ((b - track_start) / duration).clamp(0.0, 1.0) as f32;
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
                let position = ((a - track_start) / duration).clamp(0.0, 1.0) as f32;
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
            for chapter in snapshot.chapters.iter().filter(|chapter| {
                let relative = chapter.start_secs - track_start;
                relative > 0.0 && relative < duration
            }) {
                if let Some(fraction) = track_marker_fraction(snapshot, chapter.start_secs) {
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
            }
            for bookmark in &snapshot.bookmarks {
                if let Some(fraction) = track_marker_fraction(snapshot, bookmark.position_secs) {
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

    let total_tooltip = tooltip_text(
        locale,
        &resolved_bindings,
        if show_remaining {
            Key::TooltipShowTotal
        } else {
            Key::TooltipShowRemaining
        },
        None,
    );
    let seek_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .w_full()
        .child(
            div()
                .w(px(58.))
                .flex_shrink_0()
                .font_features(tabular_figures())
                .text_size(px(11.5))
                .text_color(TEXT)
                .child(time_now),
        )
        .child(seek_wrap)
        .child(with_tooltip(
            div()
                .id("hud-time-total")
                .w(px(58.))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .font_features(tabular_figures())
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .cursor_pointer()
                .hover(|style| style.text_color(TEXT))
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut appearance = this.controller.config().appearance.clone();
                    appearance.show_remaining_time = !appearance.show_remaining_time;
                    if let Ok(events) = this.controller.update_appearance_config(appearance) {
                        let _ = this.apply_controller_events(events, cx);
                    }
                    this.controls_visible = true;
                    this.last_mouse_activity = Instant::now();
                    cx.notify();
                }))
                .child(time_total),
            total_tooltip,
        ));

    let paused_on_video = snapshot.status == PlaybackStatus::Paused
        && snapshot.has_video
        && snapshot.source.is_some()
        && capabilities::supports_feature(&snapshot.capabilities, BackendFeature::FrameStep);
    let mut transport = div().flex().flex_row().items_center().gap(px(4.));
    if paused_on_video {
        transport = transport.child(with_tooltip(
            compact_icon_button("hud-step-back", IconName::StepBack, palette).on_click(
                cx.listener(|this, _, _, cx| {
                    let events = this.controller.frame_step_backward();
                    this.apply_and_show(events, cx);
                }),
            ),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::ActionFrameStepBackward,
                Some("frame_step_backward"),
            ),
        ));
    }
    transport = transport.child(with_tooltip(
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
        tooltip_text(
            locale,
            &resolved_bindings,
            if playing { Key::Pause } else { Key::Play },
            Some("play_pause"),
        ),
    ));
    if paused_on_video {
        transport = transport.child(with_tooltip(
            compact_icon_button("hud-step-forward", IconName::StepForward, palette).on_click(
                cx.listener(|this, _, _, cx| {
                    let events = this.controller.frame_step_forward();
                    this.apply_and_show(events, cx);
                }),
            ),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::ActionFrameStepForward,
                Some("frame_step_forward"),
            ),
        ));
    }
    transport = transport
        .child(with_tooltip(
            icon_button("hud-prev", IconName::SkipBack, false, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.previous_track();
                    this.apply_and_show(events, cx);
                },
            )),
            tooltip_text(locale, &resolved_bindings, Key::Previous, Some("previous")),
        ))
        .child(with_tooltip(
            icon_button("hud-next", IconName::SkipForward, false, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.next_track();
                    this.apply_and_show(events, cx);
                },
            )),
            tooltip_text(locale, &resolved_bindings, Key::Next, Some("next")),
        ));

    let ab_active = (snapshot.ab_loop_a.is_some() || snapshot.ab_loop_b.is_some())
        && capabilities::supports_feature(&snapshot.capabilities, BackendFeature::AbLoop);
    let video_loaded = snapshot.has_video && snapshot.source.is_some();
    let mut extras = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.))
        .child(with_tooltip(
            icon_button("hud-mute", mute_icon, snapshot.muted, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.toggle_mute();
                    this.apply_and_show(events, cx);
                },
            )),
            tooltip_text(locale, &resolved_bindings, Key::ActionMute, Some("mute")),
        ))
        .child(
            div().w(px(84.)).child(
                Slider::new(&view.volume_slider)
                    .w_full()
                    .tab_stop(false)
                    .accessibility_label(i18n::translate(locale, Key::Volume)),
            ),
        )
        .child(div().w(px(4.)))
        .child(with_tooltip(
            text_button(
                "hud-speed",
                speed_label,
                view.open_menu == Some(MenuKind::Speed),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Speed, cx))),
            tooltip_text(locale, &resolved_bindings, Key::PlaybackSpeed, None),
        ))
        .child(with_tooltip(
            icon_button(
                "hud-audio",
                IconName::AudioLines,
                view.open_menu == Some(MenuKind::Audio),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Audio, cx))),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::AudioTrack,
                Some("cycle_audio"),
            ),
        ))
        .child(with_tooltip(
            icon_button(
                "hud-video",
                IconName::SlidersHorizontal,
                view.open_menu == Some(MenuKind::Video),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Video, cx))),
            tooltip_text(locale, &resolved_bindings, Key::Video, None),
        ))
        .child(with_tooltip(
            icon_button(
                "hud-subtitles",
                IconName::Captions,
                view.open_menu == Some(MenuKind::Subtitles) || has_subtitle,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Subtitles, cx))),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::TabSubtitles,
                Some("cycle_subtitle"),
            ),
        ));
    if !snapshot.chapters.is_empty()
        && capabilities::supports_feature(&snapshot.capabilities, BackendFeature::Chapters)
    {
        extras = extras.child(with_tooltip(
            icon_button(
                "hud-chapters",
                IconName::ListOrdered,
                view.open_menu == Some(MenuKind::Chapters),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Chapters, cx))),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::Chapters,
                Some("chapter_next"),
            ),
        ));
    }
    extras = extras.child(with_tooltip(
        icon_button(
            "hud-bookmarks",
            IconName::Bookmark,
            view.open_menu == Some(MenuKind::Bookmarks) || !snapshot.bookmarks.is_empty(),
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::Bookmarks, cx))),
        tooltip_text(
            locale,
            &resolved_bindings,
            Key::Bookmarks,
            Some("toggle_bookmarks"),
        ),
    ));
    if video_loaded
        && capabilities::supports_feature(&snapshot.capabilities, BackendFeature::Screenshot)
    {
        extras = extras.child(with_tooltip(
            icon_button("hud-screenshot", IconName::Camera, false, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.take_screenshot(ScreenshotMode::Subtitles);
                    this.apply_and_show(events, cx);
                },
            )),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::Screenshot,
                Some("screenshot"),
            ),
        ));
    }
    if ab_active {
        extras = extras.child(with_tooltip(
            text_button("hud-ab-loop", "A-B".to_string(), true, palette).on_click(cx.listener(
                |this, _, _, cx| {
                    let events = this.controller.cycle_ab_loop();
                    this.apply_and_show(events, cx);
                },
            )),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::ActionAbLoop,
                Some("ab_loop"),
            ),
        ));
    }
    extras = extras
        .child(with_tooltip(
            icon_button(
                "hud-sleep-timer",
                IconName::Timer,
                view.open_menu == Some(MenuKind::SleepTimer) || snapshot.sleep_timer.is_active(),
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(MenuKind::SleepTimer, cx))),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::SleepTimer,
                Some("toggle_sleep_timer"),
            ),
        ))
        .child(with_tooltip(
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
            tooltip_text(locale, &resolved_bindings, Key::TooltipRepeatMode, None),
        ))
        .child(with_tooltip(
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
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle_sidebar(window, cx);
            })),
            tooltip_text(
                locale,
                &resolved_bindings,
                Key::CtxPlaylistSidebar,
                Some("toggle_sidebar"),
            ),
        ));

    let mut hud = div()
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
        }));
    if let Some(summary) = hud_metadata_summary(snapshot) {
        hud = hud.child(
            div()
                .id("hud-metadata")
                .w_full()
                .truncate()
                .text_size(px(11.))
                .text_color(TEXT_MUTED)
                .child(summary),
        );
    }
    hud.child(seek_row)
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

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::{ChapterInfo, MediaMetadata};

    #[test]
    fn hud_metadata_summary_includes_stream_artist_and_album() {
        let snapshot = PlayerSnapshot {
            title: "Live Song".into(),
            metadata: Some(MediaMetadata {
                artist: Some("Artist".into()),
                album: Some("Album".into()),
                ..MediaMetadata::default()
            }),
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            hud_metadata_summary(&snapshot).as_deref(),
            Some("Live Song · Artist · Album")
        );
        let cleared = PlayerSnapshot {
            title: "Live Song".into(),
            metadata: Some(MediaMetadata::default()),
            ..PlayerSnapshot::default()
        };
        assert_eq!(hud_metadata_summary(&cleared).as_deref(), Some("Live Song"));
        assert_eq!(hud_metadata_summary(&PlayerSnapshot::default()), None);
    }

    fn bookmark(id: i64, position_secs: f64, label: &str) -> Bookmark {
        Bookmark {
            id,
            uri: "file:///music/album.flac".into(),
            position_secs,
            label: label.into(),
            created_at: 0,
            end_secs: None,
            note: String::new(),
        }
    }

    #[test]
    fn hud_preview_and_markers_use_track_relative_coordinates() {
        let snapshot = PlayerSnapshot {
            position: 75.0,
            duration: 240.0,
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            chapters: vec![
                ChapterInfo {
                    index: 0,
                    title: "Before track".into(),
                    start_secs: 30.0,
                },
                ChapterInfo {
                    index: 1,
                    title: "Active".into(),
                    start_secs: 70.0,
                },
            ],
            bookmarks: vec![
                bookmark(1, 30.0, "outside"),
                bookmark(2, 90.0, ""),
                bookmark(3, 180.0, "outside"),
            ],
            ..PlayerSnapshot::default()
        };

        assert_eq!(snapshot.display_position(), 15.0);
        assert_eq!(snapshot.display_duration(), 60.0);
        assert_eq!(track_marker_fraction(&snapshot, 60.0), Some(0.0));
        assert_eq!(track_marker_fraction(&snapshot, 90.0), Some(0.5));
        assert_eq!(track_marker_fraction(&snapshot, 120.0), Some(1.0));
        assert_eq!(track_marker_fraction(&snapshot, 30.0), None);
        assert_eq!(track_marker_fraction(&snapshot, 180.0), None);

        assert_eq!(preview_chapter_title(&snapshot, 0.0, Locale::En), None);
        assert_eq!(
            preview_chapter_title(&snapshot, 10.0, Locale::En),
            Some("Active".to_string())
        );

        let (matched_bookmark, relative) = nearest_bookmark_relative(&snapshot, 30.0).unwrap();
        assert_eq!(matched_bookmark.id, 2);
        assert_eq!(relative, 30.0);
        assert_eq!(preview_bookmark_label(matched_bookmark, relative), "0:30");
        assert!(nearest_bookmark_relative(&snapshot, 0.0).is_none());

        let ordinary = PlayerSnapshot {
            position: 90.0,
            duration: 120.0,
            bookmarks: vec![bookmark(4, 60.0, "Mid")],
            ..PlayerSnapshot::default()
        };
        assert_eq!(track_marker_fraction(&ordinary, 60.0), Some(0.5));
        assert!(nearest_bookmark_relative(&ordinary, 59.0).is_some());
        assert!(preview_chapter_title(&ordinary, 0.0, Locale::En).is_none());

        let untitled = PlayerSnapshot {
            duration: 120.0,
            chapters: vec![ChapterInfo {
                index: 0,
                title: "   ".into(),
                start_secs: 0.0,
            }],
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            preview_chapter_title(&untitled, 10.0, Locale::En),
            Some("Chapter 1".to_string())
        );
        assert_eq!(
            preview_chapter_title(&untitled, 10.0, Locale::ZhCn),
            Some("章节 1".to_string())
        );
    }

    #[test]
    fn remaining_time_uses_track_relative_timeline_and_formatting() {
        let snapshot = PlayerSnapshot {
            position: 3815.0,
            duration: 6200.0,
            track_range_start: Some(10.0),
            track_range_end: Some(6140.0),
            ..PlayerSnapshot::default()
        };
        assert_eq!(snapshot.display_duration(), 6130.0);
        assert_eq!(snapshot.display_position(), 3805.0);
        assert_eq!(
            seek_time_label(
                snapshot.display_position(),
                snapshot.display_duration(),
                false
            ),
            "1:42:10"
        );
        assert_eq!(
            seek_time_label(
                snapshot.display_position(),
                snapshot.display_duration(),
                true
            ),
            "-0:38:45"
        );
        assert_eq!(format_remaining_time(30.0, 120.0), "-1:30");
        assert_eq!(format_remaining_time(130.0, 120.0), "-0:00");
        assert_eq!(format_remaining_time(f64::NAN, 120.0), "-2:00");
        assert_eq!(format_remaining_time(10.0, 0.0), "0:00");
    }

    #[test]
    fn hud_tooltip_and_remaining_time_copy_are_localized() {
        let bindings = lumina_core::Config::default().resolved_keybindings();
        assert_eq!(
            tooltip_text(
                crate::i18n::Locale::En,
                &bindings,
                Key::CtxFullscreen,
                Some("fullscreen")
            ),
            "Fullscreen (F)"
        );
        assert_eq!(
            tooltip_text(
                crate::i18n::Locale::ZhCn,
                &bindings,
                Key::CtxFullscreen,
                Some("fullscreen")
            ),
            "全屏 (F)"
        );
        assert_eq!(
            tooltip_text(
                crate::i18n::Locale::ZhCn,
                &bindings,
                Key::ActionMute,
                Some("mute")
            ),
            "静音 / 取消静音 (M)"
        );
    }
}
