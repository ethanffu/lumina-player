//! Mini Player views (video overlay and compact audio card).

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Pixels, ScrollEvent, Size, StatefulInteractiveElement, Styled,
    div, hsla, linear_color_stop, linear_gradient, px, relative, rgb, size,
};
use gpui_component::slider::Slider;
use gpui_kit_assets::IconName;
use lumina_core::{MediaSource, PlaybackStatus, PlayerSnapshot, format_duration};
use std::time::Instant;

use crate::i18n::{self, Key};
use crate::player::{PlayerView, display_progress};
use crate::theme::{UiPalette, palette};
use crate::video_canvas;

fn preferred_audio_title_with_preference(
    metadata_title: Option<&str>,
    snapshot_title: &str,
    source_name: Option<&str>,
    prefer_snapshot: bool,
) -> String {
    let metadata_title = metadata_title
        .map(str::trim)
        .filter(|title| !title.is_empty());
    let snapshot_title = snapshot_title.trim();
    if prefer_snapshot && !snapshot_title.is_empty() {
        return snapshot_title.to_string();
    }
    if let Some(title) = metadata_title {
        return title.to_string();
    }
    if !snapshot_title.is_empty() {
        return snapshot_title.to_string();
    }
    source_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_default()
}

fn clean_metadata_text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

fn preferred_audio_artist<'a>(
    metadata_artist: Option<&'a str>,
    snapshot: &'a PlayerSnapshot,
) -> Option<&'a str> {
    clean_metadata_text(metadata_artist)
        .or_else(|| {
            clean_metadata_text(
                snapshot
                    .metadata
                    .as_ref()
                    .and_then(|meta| meta.artist.as_deref()),
            )
        })
        .or_else(|| {
            clean_metadata_text(
                snapshot
                    .metadata
                    .as_ref()
                    .and_then(|meta| meta.album.as_deref()),
            )
        })
}

/// Prefer embedded metadata title, then the controller snapshot title, and
/// only fall back to the raw source display name when both are empty.
#[cfg(test)]
fn preferred_audio_title(
    metadata_title: Option<&str>,
    snapshot_title: &str,
    source_name: Option<&str>,
) -> String {
    preferred_audio_title_with_preference(metadata_title, snapshot_title, source_name, false)
}

/// CUE tracks use their own range-specific title even though the backing
/// file's embedded tags describe the whole album.
fn preferred_audio_title_for_snapshot(
    snapshot: &PlayerSnapshot,
    metadata_title: Option<&str>,
    source_name: Option<&str>,
) -> String {
    preferred_audio_title_with_preference(
        metadata_title,
        &snapshot.title,
        source_name,
        snapshot.has_track_range(),
    )
}

/// Width of the mini player video window.
pub const MINI_VIDEO_WIDTH: f32 = 420.0;
/// Width of the audio-only / idle mini player window.
pub const MINI_AUDIO_WIDTH: f32 = 400.0;
/// Height of the audio-only / idle mini player window.
pub const MINI_AUDIO_HEIGHT: f32 = 124.0;

/// Compute the compact Mini Player window size.
///
/// * video mode: 420px wide, height derived from the video aspect ratio
///   (default 16:9), clamped to `180..=320px`;
/// * audio-only / idle: `400×124px`.
pub fn mini_window_size(has_video: bool, video_aspect: Option<f32>) -> Size<Pixels> {
    if !has_video {
        return size(px(MINI_AUDIO_WIDTH), px(MINI_AUDIO_HEIGHT));
    }
    let aspect = video_aspect
        .filter(|value| value.is_finite() && *value > 0.05)
        .unwrap_or(16.0 / 9.0);
    let height = (MINI_VIDEO_WIDTH / aspect).round().clamp(180.0, 320.0);
    size(px(MINI_VIDEO_WIDTH), px(height))
}

fn mini_icon_button(
    id: &'static str,
    icon: IconName,
    active: bool,
    palette: UiPalette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(24.))
        .rounded_md()
        .text_size(px(14.))
        .text_color(if active {
            palette.accent
        } else {
            hsla(0.0, 0.0, 1.0, 0.86)
        })
        .when(active, |el| el.bg(palette.accent_soft_bg))
        .hover(|style| {
            style
                .bg(hsla(0.0, 0.0, 1.0, 0.16))
                .text_color(rgb(0xffffff))
        })
        .cursor_pointer()
        .child(icon)
}

fn render_controls_header(
    view: &PlayerView,
    palette: UiPalette,
    drag_title: Option<String>,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let mut drag = div()
        .id("mini-drag-region")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, event: &MouseDownEvent, window, _| {
                if event.click_count < 2 {
                    window.start_window_move();
                }
            }),
        );
    if let Some(title) = drag_title {
        drag = drag.child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(hsla(0.0, 0.0, 1.0, 0.92))
                .child(title),
        );
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.))
        .child(drag)
        .child(
            mini_icon_button(
                "mini-pin",
                if view.always_on_top {
                    IconName::PinOff
                } else {
                    IconName::Pin
                },
                view.always_on_top,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.toggle_always_on_top(window, cx);
            })),
        )
        .child(
            mini_icon_button("mini-expand", IconName::Maximize2, false, palette).on_click(
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.exit_mini_player(window, cx);
                }),
            ),
        )
        .child(
            mini_icon_button("mini-close", IconName::Close, false, palette).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.request_close_window(window, cx);
                },
            )),
        )
        .into_any_element()
}

/// Convert a seek-bar fraction into track-relative seconds for the active
/// snapshot. Returns `None` when the track has no known duration.
fn mini_seek_target_secs(snapshot: &PlayerSnapshot, fraction: f32) -> Option<f64> {
    let duration = snapshot.display_duration();
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    Some(fraction.clamp(0.0, 1.0) as f64 * duration)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MiniStageClick {
    ReturnToFullPlayer,
    TogglePlayback,
    Ignore,
}

/// Double-clicking the Mini Player stage always returns to the full player;
/// a single click toggles playback only in video mode.
pub(crate) fn mini_stage_click_action(click_count: usize, video_mode: bool) -> MiniStageClick {
    if click_count >= 2 {
        MiniStageClick::ReturnToFullPlayer
    } else if video_mode {
        MiniStageClick::TogglePlayback
    } else {
        MiniStageClick::Ignore
    }
}

impl PlayerView {
    /// Seek to the track-relative position under `window_x` on the Mini Player
    /// seek bar. Used by click and drag scrubbing.
    fn seek_mini_bar_at(&mut self, window_x: f32, cx: &mut Context<Self>) {
        let bounds = self.mini_seek_bounds.get();
        let width = bounds.size.width.as_f32();
        if width <= 0.0 {
            return;
        }
        let fraction = ((window_x - bounds.origin.x.as_f32()) / width).clamp(0.0, 1.0);
        let target = {
            let snapshot = self.controller.snapshot();
            mini_seek_target_secs(snapshot, fraction)
        };
        if let Some(target) = target {
            let events = self.controller.seek_track_relative(target);
            self.apply_and_show(events, cx);
        }
    }
}

fn mini_seek_bar(
    view: &PlayerView,
    progress: f32,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let bounds_cell_draw = view.mini_seek_bounds.clone();
    div()
        .id("mini-seek")
        .relative()
        .flex()
        .items_center()
        .w_full()
        .h(px(14.))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _window, cx| {
                cx.stop_propagation();
                this.mini_seek_dragging = true;
                this.seek_mini_bar_at(event.position.x.as_f32(), cx);
            }),
        )
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            if !this.mini_seek_dragging {
                return;
            }
            if !event.dragging() {
                this.mini_seek_dragging = false;
                return;
            }
            cx.stop_propagation();
            this.seek_mini_bar_at(event.position.x.as_f32(), cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, _| {
                this.mini_seek_dragging = false;
            }),
        )
        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        .child(
            div()
                .w_full()
                .h(px(3.))
                .rounded_full()
                .bg(hsla(0.0, 0.0, 1.0, 0.22))
                .relative()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(relative(progress.clamp(0.0, 1.0)))
                        .rounded_full()
                        .bg(palette.accent),
                ),
        )
        .child(
            gpui::canvas(
                move |bounds, _window, _cx| {
                    bounds_cell_draw.set(bounds);
                },
                |_bounds, (), _window, _cx| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bottom_0(),
        )
        .into_any_element()
}

fn transport_buttons(
    _view: &PlayerView,
    snapshot: &PlayerSnapshot,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let playing = matches!(
        snapshot.status,
        PlaybackStatus::Playing | PlaybackStatus::Loading
    );
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.))
        .child(
            mini_icon_button("mini-prev", IconName::SkipBack, false, palette).on_click(
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    let events = this.controller.previous_track();
                    this.apply_and_show(events, cx);
                }),
            ),
        )
        .child(
            mini_icon_button(
                "mini-play",
                if playing {
                    IconName::Pause
                } else {
                    IconName::Play
                },
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.toggle_pause();
                this.apply_and_show(events, cx);
            })),
        )
        .child(
            mini_icon_button("mini-next", IconName::SkipForward, false, palette).on_click(
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    let events = this.controller.next_track();
                    this.apply_and_show(events, cx);
                }),
            ),
        )
        .into_any_element()
}

fn render_video_mini(
    view: &PlayerView,
    snapshot: &PlayerSnapshot,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let weak = cx.weak_entity();
    let canvas = video_canvas::video_canvas(view.current_frame(), move |size, window, cx| {
        let scale = window.scale_factor();
        let width = (size.width.as_f32() * scale).round().max(0.0) as u32;
        let height = (size.height.as_f32() * scale).round().max(0.0) as u32;
        let _ = weak.update(cx, |this, cx| this.note_canvas_size(width, height, cx));
    });
    let title = if snapshot.title.trim().is_empty() {
        view.locale.fmt(Key::AppName, &[])
    } else {
        snapshot.title.clone()
    };
    let controls = view.controls_visible;
    let progress = display_progress(snapshot);
    let elapsed = format_duration(view.displayed_position());
    let total = format_duration(snapshot.display_duration());

    let mut root = div()
        .id("mini-player-video")
        .size_full()
        .relative()
        .overflow_hidden()
        .bg(rgb(0x020306))
        .text_color(rgb(0xffffff))
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            if this.mini_seek_dragging {
                if event.dragging() {
                    this.seek_mini_bar_at(event.position.x.as_f32(), cx);
                } else {
                    this.mini_seek_dragging = false;
                }
            }
            this.on_mouse_activity(cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, _| this.mini_seek_dragging = false),
        )
        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
            this.on_scroll(event, cx);
        }))
        .on_hover(cx.listener(|this, hovered: &bool, _, _cx| {
            this.mini_player_hovered = *hovered;
            if *hovered {
                this.last_mouse_activity = Instant::now();
            }
        }))
        .child(
            div()
                .id("mini-video-stage")
                .size_full()
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.on_mini_stage_click(event, true, window, cx);
                }))
                .child(canvas),
        );

    if controls {
        let top_bar = div()
            .id("mini-video-top-bar")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(36.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(palette.hud_panel_bg, 0.0),
                linear_color_stop(hsla(0.0, 0.0, 0.0, 0.0), 1.0),
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .child(render_controls_header(view, palette, Some(title), cx));
        let bottom = div()
            .id("mini-video-bottom-bar")
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .h(px(54.))
            .px(px(8.))
            .pb(px(6.))
            .pt(px(12.))
            .flex()
            .flex_col()
            .justify_end()
            .gap(px(3.))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(hsla(0.0, 0.0, 0.0, 0.0), 0.0),
                linear_color_stop(hsla(0.0, 0.0, 0.0, palette.hud_panel_bg.a.max(0.78)), 1.0),
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        mini_icon_button(
                            "mini-mute",
                            if snapshot.muted || snapshot.volume <= 0.0 {
                                IconName::VolumeX
                            } else if snapshot.volume < 50.0 {
                                IconName::Volume1
                            } else {
                                IconName::Volume2
                            },
                            snapshot.muted,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let events = this.controller.toggle_mute();
                            this.apply_and_show(events, cx);
                        })),
                    )
                    .child(transport_buttons(view, snapshot, palette, cx))
                    .child(
                        div()
                            .ml_auto()
                            .text_size(px(10.5))
                            .text_color(hsla(0.0, 0.0, 1.0, 0.72))
                            .child(format!("{elapsed} / {total}")),
                    ),
            )
            .child(mini_seek_bar(view, progress, palette, cx));
        root = root.child(top_bar).child(bottom);
    }
    root.into_any_element()
}

fn render_audio_mini(
    view: &PlayerView,
    snapshot: &PlayerSnapshot,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let metadata = view.audio_metadata.as_ref();
    let source_name = snapshot.source.as_ref().map(MediaSource::display_name);
    let title = preferred_audio_title_for_snapshot(
        snapshot,
        metadata.and_then(|meta| meta.title.as_deref()),
        source_name.as_deref(),
    );
    let title = if title.trim().is_empty() {
        view.locale.fmt(Key::Unknown, &[])
    } else {
        title
    };
    let tag_artist = metadata
        .and_then(|meta| meta.artist.as_deref())
        .or_else(|| metadata.and_then(|meta| meta.album.as_deref()));
    let artist = preferred_audio_artist(tag_artist, snapshot)
        .map(str::to_string)
        .unwrap_or_else(|| view.locale.fmt(Key::UnknownArtist, &[]));
    let artwork = match view.audio_artwork.as_ref() {
        Some(image) => div()
            .size(px(62.))
            .flex_shrink_0()
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.14))
            .child(gpui::img(image.clone()).size(px(62.)).rounded_lg())
            .into_any_element(),
        None => div()
            .size(px(62.))
            .flex_shrink_0()
            .rounded_lg()
            .flex()
            .items_center()
            .justify_center()
            .bg(linear_gradient(
                160.0,
                linear_color_stop(hsla(0.72, 0.45, 0.34, 1.0), 0.0),
                linear_color_stop(hsla(palette.accent.h, 0.55, 0.26, 1.0), 1.0),
            ))
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.14))
            .text_size(px(24.))
            .text_color(hsla(0.0, 0.0, 1.0, 0.85))
            .child(IconName::Disc)
            .into_any_element(),
    };
    let favorite = snapshot.is_favorite;
    let progress = display_progress(snapshot);
    let header = render_controls_header(view, palette, None, cx);
    let root = div()
        .id("mini-player-audio")
        .size_full()
        .relative()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(10.))
        .py(px(6.))
        .bg(linear_gradient(
            135.0,
            linear_color_stop(palette.hud_panel_bg, 0.0),
            linear_color_stop(
                hsla(palette.accent.h, 0.45, 0.12, palette.hud_panel_bg.a),
                1.0,
            ),
        ))
        .border_1()
        .border_color(palette.accent_border)
        .text_color(rgb(0xffffff))
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            if this.mini_seek_dragging {
                if event.dragging() {
                    this.seek_mini_bar_at(event.position.x.as_f32(), cx);
                } else {
                    this.mini_seek_dragging = false;
                }
            }
            this.on_mouse_activity(cx);
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, _| this.mini_seek_dragging = false),
        )
        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
            this.on_scroll(event, cx);
        }))
        .on_hover(cx.listener(|this, hovered: &bool, _, _cx| {
            this.mini_player_hovered = *hovered;
            if *hovered {
                this.last_mouse_activity = Instant::now();
            }
        }))
        .child(header)
        .child(
            div()
                .id("mini-audio-stage")
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.on_mini_stage_click(event, false, window, cx);
                }))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .flex_1()
                .min_h(px(0.))
                .child(artwork)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(1.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(0xffffff))
                                        .child(title),
                                )
                                .child(
                                    mini_icon_button(
                                        "mini-favorite",
                                        if favorite {
                                            IconName::Heart
                                        } else {
                                            IconName::HeartOff
                                        },
                                        favorite,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let events = this.controller.toggle_current_favorite();
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                                ),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(hsla(0.0, 0.0, 1.0, 0.60))
                                .child(artist),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.))
                                .child(transport_buttons(view, snapshot, palette, cx))
                                .child(
                                    mini_icon_button(
                                        "mini-audio-mute",
                                        if snapshot.muted || snapshot.volume <= 0.0 {
                                            IconName::VolumeX
                                        } else if snapshot.volume < 50.0 {
                                            IconName::Volume1
                                        } else {
                                            IconName::Volume2
                                        },
                                        snapshot.muted,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            cx.stop_propagation();
                                            let events = this.controller.toggle_mute();
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                                )
                                .child(
                                    div().w(px(52.)).child(
                                        Slider::new(&view.volume_slider)
                                            .w_full()
                                            .tab_stop(false)
                                            .accessibility_label(i18n::translate(
                                                view.locale,
                                                Key::Volume,
                                            )),
                                    ),
                                )
                                .child(
                                    div()
                                        .ml_auto()
                                        .text_size(px(10.))
                                        .text_color(hsla(0.0, 0.0, 1.0, 0.65))
                                        .child(format!(
                                            "{} / {}",
                                            format_duration(view.displayed_position()),
                                            format_duration(snapshot.display_duration())
                                        )),
                                ),
                        ),
                ),
        )
        .child(mini_seek_bar(view, progress, palette, cx));
    root.into_any_element()
}

/// Render the active Mini Player view.
pub fn render_mini_player(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let snapshot = view.snapshot();
    let palette = palette(cx, &view.controller.config().appearance);
    let video_mode = snapshot.has_video
        && snapshot
            .metadata
            .as_ref()
            .map(|meta| meta.has_video)
            .unwrap_or(false);
    if video_mode {
        render_video_mini(view, &snapshot, palette, cx)
    } else {
        render_audio_mini(view, &snapshot, palette, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini_window_size_video_aspects_and_audio() {
        assert_eq!(mini_window_size(true, None), size(px(420.), px(236.)));
        assert_eq!(
            mini_window_size(true, Some(16.0 / 9.0)),
            size(px(420.), px(236.))
        );
        assert_eq!(
            mini_window_size(true, Some(21.0 / 9.0)),
            size(px(420.), px(180.))
        );
        assert_eq!(
            mini_window_size(true, Some(9.0 / 16.0)),
            size(px(420.), px(320.))
        );
        assert_eq!(mini_window_size(true, Some(0.0)), size(px(420.), px(236.)));
        assert_eq!(
            mini_window_size(false, Some(16.0 / 9.0)),
            size(px(400.), px(124.))
        );
        assert_eq!(mini_window_size(false, None), size(px(400.), px(124.)));
    }

    #[test]
    fn ranged_mini_player_displays_and_seeks_track_relative_time() {
        let snapshot = PlayerSnapshot {
            position: 75.0,
            duration: 240.0,
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            ..PlayerSnapshot::default()
        };
        assert_eq!(snapshot.display_position(), 15.0);
        assert_eq!(snapshot.display_duration(), 60.0);
        assert!((display_progress(&snapshot) - 0.25).abs() < 1e-6);
        assert_eq!(mini_seek_target_secs(&snapshot, 0.5), Some(30.0));
        assert_eq!(mini_seek_target_secs(&snapshot, 1.5), Some(60.0));
        assert_eq!(mini_seek_target_secs(&snapshot, -0.5), Some(0.0));
        assert_eq!(snapshot.display_to_absolute_position(30.0), 90.0);

        let ordinary = PlayerSnapshot {
            position: 30.0,
            duration: 120.0,
            ..PlayerSnapshot::default()
        };
        assert!((display_progress(&ordinary) - 0.25).abs() < 1e-6);
        assert_eq!(mini_seek_target_secs(&ordinary, 0.5), Some(60.0));
        assert_eq!(mini_seek_target_secs(&PlayerSnapshot::default(), 0.5), None);
    }

    #[test]
    fn mini_stage_double_click_returns_to_full_player() {
        assert_eq!(
            mini_stage_click_action(2, true),
            MiniStageClick::ReturnToFullPlayer
        );
        assert_eq!(
            mini_stage_click_action(2, false),
            MiniStageClick::ReturnToFullPlayer
        );
        assert_eq!(
            mini_stage_click_action(1, true),
            MiniStageClick::TogglePlayback
        );
        assert_eq!(mini_stage_click_action(1, false), MiniStageClick::Ignore);
    }

    #[test]
    fn audio_mini_artist_falls_back_to_stream_metadata() {
        let snapshot = PlayerSnapshot {
            metadata: Some(lumina_core::MediaMetadata {
                artist: Some("Stream Artist".into()),
                ..lumina_core::MediaMetadata::default()
            }),
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            preferred_audio_artist(None, &snapshot),
            Some("Stream Artist")
        );
        assert_eq!(
            preferred_audio_artist(Some("Tag Artist"), &snapshot),
            Some("Tag Artist")
        );
        let cleared = PlayerSnapshot::default();
        assert_eq!(preferred_audio_artist(None, &cleared), None);
    }

    #[test]
    fn audio_mini_title_prefers_snapshot_over_raw_source_name() {
        assert_eq!(
            preferred_audio_title(Some("Tagged"), "Snapshot", Some("raw.flac")),
            "Tagged"
        );
        assert_eq!(
            preferred_audio_title(None, "Snapshot Title", Some("raw.flac")),
            "Snapshot Title"
        );
        assert_eq!(
            preferred_audio_title(Some("   "), "  ", Some("raw.flac")),
            "raw.flac"
        );
        assert_eq!(preferred_audio_title(None, "", None), "");
    }

    #[test]
    fn ranged_audio_mini_title_prefers_cue_track_title() {
        let ranged = PlayerSnapshot {
            title: "Track Two".into(),
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            preferred_audio_title_for_snapshot(&ranged, Some("Backing Album"), Some("album.flac")),
            "Track Two"
        );
        let ranged_without_title = PlayerSnapshot {
            title: "  ".into(),
            ..ranged
        };
        assert_eq!(
            preferred_audio_title_for_snapshot(
                &ranged_without_title,
                Some("Backing Album"),
                Some("album.flac")
            ),
            "Backing Album"
        );
        let ordinary = PlayerSnapshot {
            title: "Snapshot Title".into(),
            ..PlayerSnapshot::default()
        };
        assert_eq!(
            preferred_audio_title_for_snapshot(&ordinary, Some("Tagged Title"), Some("song.flac")),
            "Tagged Title"
        );
    }
}
