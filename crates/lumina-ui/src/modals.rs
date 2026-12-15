//! In-app modal overlays: Open URL, playlist naming and the Settings panel.
//!
//! Modals render as siblings of the `LuminaPlayer` key context so that text
//! input fields never trigger playback shortcuts.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, ElementId, Entity, FontWeight, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Subscription, Window, div, hsla, px, rgb,
    rgba,
};
use gpui_component::Sizable;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use lumina_core::backend::SPEED_PRESETS;
use lumina_core::config::{ScreenshotConfig, default_keybindings, screenshot_dir};
use lumina_core::{Config, HwDecMode, RepeatMode, ScreenshotFormat, format_speed};

use crate::keymap;
use crate::player::PlayerView;

const TEXT: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.92);
const TEXT_MUTED: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.55);
const ACCENT: gpui::Hsla = hsla(0.58, 0.95, 0.68, 1.0);
const DANGER: gpui::Hsla = hsla(0.0, 0.78, 0.64, 1.0);
const BORDER: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.14);
const PANEL_BG: gpui::Hsla = hsla(0.65, 0.16, 0.09, 0.98);

/// All logical actions shown in the Shortcuts tab, in display order.
pub(crate) const ACTION_LABELS: &[(&str, &str)] = &[
    ("play_pause", "Play / Pause"),
    ("seek_backward", "Seek Backward 5s"),
    ("seek_forward", "Seek Forward 5s"),
    ("seek_backward_large", "Seek Backward 30s"),
    ("seek_forward_large", "Seek Forward 30s"),
    ("volume_up", "Volume Up"),
    ("volume_down", "Volume Down"),
    ("mute", "Mute / Unmute"),
    ("fullscreen", "Toggle Fullscreen"),
    ("exit_fullscreen", "Exit Fullscreen / Close"),
    ("speed_down", "Speed Down"),
    ("speed_up", "Speed Up"),
    ("speed_reset", "Reset Speed"),
    ("cycle_subtitle", "Cycle Subtitle"),
    ("cycle_secondary_subtitle", "Cycle Secondary Subtitle"),
    ("cycle_audio", "Cycle Audio Track"),
    ("subtitle_delay_down", "Subtitle Delay Down"),
    ("subtitle_delay_up", "Subtitle Delay Up"),
    ("stats", "Toggle Diagnostics"),
    ("toggle_sidebar", "Toggle Sidebar"),
    ("open_file", "Open File"),
    ("open_url", "Open URL"),
    ("open_settings", "Open Settings"),
    ("next", "Next Item"),
    ("previous", "Previous Item"),
    ("quit", "Quit"),
    ("chapter_prev", "Previous Chapter"),
    ("chapter_next", "Next Chapter"),
    ("ab_loop", "Cycle A-B Loop"),
    ("ab_loop_clear", "Clear A-B Loop"),
    ("screenshot", "Screenshot (with subtitles)"),
    ("screenshot_video", "Screenshot (video only)"),
    ("frame_step_forward", "Next Frame"),
    ("frame_step_backward", "Previous Frame"),
    ("audio_delay_down", "Audio Delay Down"),
    ("audio_delay_up", "Audio Delay Up"),
    ("rotate_video", "Rotate Video"),
    ("toggle_always_on_top", "Toggle Always on Top"),
    ("add_bookmark", "Add Bookmark"),
    ("toggle_bookmarks", "Toggle Bookmarks"),
    ("toggle_lyrics", "Toggle Lyrics"),
];

const CODEPAGES: &[&str] = &["uchardet", "utf-8", "gb18030", "big5", "shift_jis"];
const DELAY_STEPS: &[f64] = &[0.05, 0.1, 0.25, 0.5];
const VOLUME_PRESETS: &[f64] = &[25.0, 50.0, 75.0, 100.0, 125.0, 150.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlaylistNamePurpose {
    SaveQueue,
    Create,
    Rename(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    Playback,
    Subtitles,
    Shortcuts,
}

pub(crate) struct OpenUrlModal {
    pub input: Entity<InputState>,
    pub _subscription: Subscription,
}

pub(crate) struct PlaylistNameModal {
    pub purpose: PlaylistNamePurpose,
    pub input: Entity<InputState>,
    pub _subscription: Subscription,
}

pub(crate) struct BookmarkLabelModal {
    pub bookmark_id: i64,
    pub input: Entity<InputState>,
    pub _subscription: Subscription,
}

pub(crate) struct SettingsModal {
    pub tab: SettingsTab,
    pub hwdec: HwDecMode,
    pub resume_playback: bool,
    pub seek_thumbnails: bool,
    pub repeat_mode: RepeatMode,
    pub volume: f64,
    pub speed: f64,
    pub subtitle_auto_load: bool,
    pub subtitle_font: Entity<InputState>,
    pub subtitle_font_size: f32,
    pub subtitle_secondary_font_size: f32,
    pub subtitle_codepage: String,
    pub subtitle_delay_step: f64,
    pub screenshot_directory: Option<PathBuf>,
    pub screenshot_format: ScreenshotFormat,
    pub shortcut_inputs: Vec<(String, String, Entity<InputState>)>,
    pub _subscriptions: Vec<Subscription>,
}

pub(crate) enum Modal {
    OpenUrl(OpenUrlModal),
    PlaylistName(PlaylistNameModal),
    BookmarkLabel(BookmarkLabelModal),
    Settings(SettingsModal),
}

fn modal_button(id: impl Into<ElementId>, label: &str, primary: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(32.))
        .px(px(14.))
        .rounded_md()
        .border_1()
        .border_color(if primary {
            hsla(0.58, 0.9, 0.6, 0.6)
        } else {
            BORDER
        })
        .bg(if primary {
            hsla(0.58, 0.75, 0.46, 0.9)
        } else {
            hsla(0.0, 0.0, 1.0, 0.07)
        })
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if primary {
            hsla(0.0, 0.0, 1.0, 0.98)
        } else {
            TEXT
        })
        .cursor_pointer()
        .hover(move |style| {
            if primary {
                style.bg(hsla(0.58, 0.8, 0.55, 1.0))
            } else {
                style.bg(hsla(0.0, 0.0, 1.0, 0.14))
            }
        })
        .child(label.to_string())
}

fn choice_button(
    id: impl Into<ElementId>,
    label: impl Into<String>,
    selected: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .px(px(10.))
        .rounded_md()
        .border_1()
        .border_color(if selected {
            hsla(0.58, 0.9, 0.6, 0.55)
        } else {
            BORDER
        })
        .when(selected, |el| el.bg(hsla(0.58, 0.9, 0.55, 0.22)))
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if selected { ACCENT } else { TEXT })
        .cursor_pointer()
        .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.12)))
        .child(label.into())
}

fn section_label(title: &str) -> AnyElement {
    div()
        .pt(px(6.))
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(TEXT_MUTED)
        .child(title.to_uppercase())
        .into_any_element()
}

fn modal_shell(
    title: &str,
    subtitle: Option<&str>,
    width: f32,
    height: Option<f32>,
    body: AnyElement,
    footer: AnyElement,
) -> AnyElement {
    let mut panel = div()
        .flex()
        .flex_col()
        .w(px(width))
        .max_h(px(600.))
        .rounded_2xl()
        .bg(PANEL_BG)
        .border_1()
        .border_color(hsla(0.0, 0.0, 1.0, 0.18))
        .shadow_2xl()
        .overflow_hidden()
        .text_color(TEXT);
    if let Some(height) = height {
        panel = panel.h(px(height));
    }
    let mut header = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(18.))
        .pt(px(16.))
        .pb(px(10.))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(title.to_string()),
        );
    if let Some(subtitle) = subtitle {
        header = header.child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(subtitle.to_string()),
        );
    }
    panel
        .child(header)
        .child(div().flex().flex_col().flex_1().min_h(px(0.)).child(body))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .px(px(18.))
                .py(px(12.))
                .border_t_1()
                .border_color(BORDER)
                .child(footer),
        )
        .into_any_element()
}

fn render_open_url(
    view: &PlayerView,
    modal: &OpenUrlModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let _ = view;
    let body = div()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child("Enter a network stream URL (http, https, rtsp, rtmp, mms…)."),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button("modal-open-url-cancel", "Cancel", false).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_modal(window, cx);
                },
            )),
        )
        .child(div().ml_auto())
        .child(
            modal_button("modal-open-url-enqueue", "Enqueue", false).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.submit_open_url(true, window, cx);
                },
            )),
        )
        .child(
            modal_button("modal-open-url-play", "Play Now", true).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.submit_open_url(false, window, cx);
                },
            )),
        )
        .into_any_element();
    modal_shell(
        "Open URL",
        Some("Play a network stream or URL"),
        520.0,
        None,
        body,
        footer,
    )
}

fn render_playlist_name(modal: &PlaylistNameModal, cx: &mut Context<PlayerView>) -> AnyElement {
    let (title, hint, confirm_label) = match modal.purpose {
        PlaylistNamePurpose::SaveQueue => (
            "Save Queue as Playlist",
            "Give the current queue a name so you can load it later.",
            "Save",
        ),
        PlaylistNamePurpose::Create => {
            ("New Playlist", "Create an empty named playlist.", "Create")
        }
        PlaylistNamePurpose::Rename(_) => (
            "Rename Playlist",
            "Enter a new name for this playlist.",
            "Rename",
        ),
    };
    let body = div()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(hint.to_string()),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button("modal-playlist-cancel", "Cancel", false).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_modal(window, cx);
                },
            )),
        )
        .child(div().ml_auto())
        .child(
            modal_button("modal-playlist-confirm", confirm_label, true).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.submit_playlist_name(window, cx);
                },
            )),
        )
        .into_any_element();
    modal_shell(title, Some(hint), 460.0, None, body, footer)
}

fn render_bookmark_label(modal: &BookmarkLabelModal, cx: &mut Context<PlayerView>) -> AnyElement {
    let body = div()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child("Enter a new label for this bookmark."),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button("modal-bookmark-cancel", "Cancel", false).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_modal(window, cx);
                },
            )),
        )
        .child(div().ml_auto())
        .child(
            modal_button("modal-bookmark-confirm", "Rename", true).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.submit_bookmark_label(window, cx);
                },
            )),
        )
        .into_any_element();
    modal_shell(
        "Rename Bookmark",
        Some("Update the bookmark label"),
        460.0,
        None,
        body,
        footer,
    )
}

fn render_playback_tab(settings: &SettingsModal, cx: &mut Context<PlayerView>) -> AnyElement {
    let hwdec_modes = HwDecMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.hwdec == mode;
            let label = match mode {
                HwDecMode::AutoSafe => "Auto (safe)",
                HwDecMode::VaApi => "VA-API",
                HwDecMode::NvDec => "NVDEC",
                HwDecMode::Vulkan => "Vulkan Video",
                HwDecMode::Off => "Software",
            };
            choice_button(("settings-hwdec", index), label, selected).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.hwdec = mode;
                    }
                    cx.notify();
                },
            ))
        })
        .collect::<Vec<_>>();

    let repeat_modes = RepeatMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.repeat_mode == mode;
            choice_button(("settings-repeat", index), mode.label(), selected).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.repeat_mode = mode;
                    }
                    cx.notify();
                },
            ))
        })
        .collect::<Vec<_>>();

    let volume_presets = VOLUME_PRESETS
        .iter()
        .copied()
        .map(|preset| {
            let selected = (settings.volume - preset).abs() < 0.01;
            choice_button(
                ("settings-volume", preset as usize),
                format!("{preset:.0}%"),
                selected,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.volume = preset;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let speed_presets = SPEED_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, preset)| {
            let selected = (settings.speed - preset).abs() < 0.005;
            choice_button(("settings-speed", index), format_speed(preset), selected).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.speed = preset;
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();

    let screenshot_directory = screenshot_dir(&ScreenshotConfig {
        directory: settings.screenshot_directory.clone(),
        format: settings.screenshot_format,
    });
    let screenshot_formats = [ScreenshotFormat::Png, ScreenshotFormat::Jpeg]
        .into_iter()
        .enumerate()
        .map(|(index, format)| {
            let selected = settings.screenshot_format == format;
            let label = match format {
                ScreenshotFormat::Png => "PNG",
                ScreenshotFormat::Jpeg => "JPEG",
            };
            choice_button(("settings-screenshot-format", index), label, selected).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.screenshot_format = format;
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();

    div()
        .id("settings-panel-playback")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(section_label("Hardware decoding"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(hwdec_modes),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(TEXT)
                        .child("Resume playback"),
                )
                .child(
                    Switch::new("settings-resume")
                        .checked(settings.resume_playback)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.resume_playback = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(TEXT)
                                .child("Seek-bar video thumbnails"),
                        )
                        .child(div().text_size(px(10.5)).text_color(TEXT_MUTED).child(
                            "Decode preview frames when hovering the seek bar (local video)",
                        )),
                )
                .child(
                    Switch::new("settings-seek-thumbnails")
                        .checked(settings.seek_thumbnails)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.seek_thumbnails = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(section_label("Default repeat / shuffle mode"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(repeat_modes),
        )
        .child(section_label("Default volume"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(volume_presets),
        )
        .child(section_label("Default playback speed"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(speed_presets),
        )
        .child(section_label("Screenshots"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child(screenshot_directory.display().to_string()),
                        )
                        .child(
                            modal_button("settings-screenshot-browse", "Choose Folder…", false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.pick_screenshot_folder(cx);
                                })),
                        )
                        .child(
                            modal_button("settings-screenshot-default", "Default", false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                                        settings.screenshot_directory = None;
                                    }
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child("Format"),
                        )
                        .children(screenshot_formats),
                ),
        )
        .into_any_element()
}

fn render_stepper(
    minus_id: &'static str,
    plus_id: &'static str,
    value: f32,
    limits: (f32, f32, f32),
    cx: &mut Context<PlayerView>,
    apply: impl Fn(&mut SettingsModal, f32) + Copy + 'static,
) -> AnyElement {
    let (step, min, max) = limits;
    let down_apply = apply;
    let up_apply = apply;
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(
            modal_button(minus_id, "−", false).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    down_apply(settings, (value - step).clamp(min, max));
                }
                cx.notify();
            })),
        )
        .child(
            div()
                .w(px(42.))
                .flex()
                .justify_center()
                .text_size(px(12.5))
                .text_color(ACCENT)
                .child(format!("{value:.0}")),
        )
        .child(
            modal_button(plus_id, "+", false).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    up_apply(settings, (value + step).clamp(min, max));
                }
                cx.notify();
            })),
        )
        .into_any_element()
}

fn render_subtitles_tab(settings: &SettingsModal, cx: &mut Context<PlayerView>) -> AnyElement {
    let codepages = CODEPAGES
        .iter()
        .copied()
        .enumerate()
        .map(|(index, codepage)| {
            let selected = settings.subtitle_codepage == codepage;
            choice_button(("settings-codepage", index), codepage, selected).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.subtitle_codepage = codepage.to_string();
                    }
                    cx.notify();
                },
            ))
        })
        .collect::<Vec<_>>();

    let delay_steps = DELAY_STEPS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, step)| {
            let selected = (settings.subtitle_delay_step - step).abs() < 1e-6;
            choice_button(("settings-delay-step", index), format!("{step}s"), selected).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.subtitle_delay_step = step;
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();

    let primary_stepper = render_stepper(
        "settings-font-size-minus",
        "settings-font-size-plus",
        settings.subtitle_font_size,
        (2.0, 12.0, 160.0),
        cx,
        |settings, value| {
            settings.subtitle_font_size = value.clamp(12.0, 160.0);
        },
    );
    let secondary_stepper = render_stepper(
        "settings-secondary-font-size-minus",
        "settings-secondary-font-size-plus",
        settings.subtitle_secondary_font_size,
        (2.0, 10.0, 160.0),
        cx,
        |settings, value| {
            settings.subtitle_secondary_font_size = value.clamp(10.0, 160.0);
        },
    );

    div()
        .id("settings-panel-subtitles")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(TEXT)
                        .child("Auto-load sibling subtitles"),
                )
                .child(
                    Switch::new("settings-sub-auto-load")
                        .checked(settings.subtitle_auto_load)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.subtitle_auto_load = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(section_label("Subtitle font"))
        .child(
            div()
                .w_full()
                .child(Input::new(&settings.subtitle_font).w_full().cleanable(true)),
        )
        .child(section_label("Font sizes"))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(div().text_size(px(12.)).text_color(TEXT).child("Primary"))
                .child(primary_stepper),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .child("Secondary (bilingual)"),
                )
                .child(secondary_stepper),
        )
        .child(section_label("Codepage"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(codepages),
        )
        .child(section_label("Subtitle delay step"))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(delay_steps),
        )
        .into_any_element()
}

fn render_shortcuts_tab(settings: &SettingsModal, cx: &mut Context<PlayerView>) -> AnyElement {
    let rows = settings
        .shortcut_inputs
        .iter()
        .map(|(_action, label, input)| {
            let chord = input.read(cx).value().trim().to_string();
            let valid = keymap::validate_chord(&chord);
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .py(px(2.))
                .child(
                    div()
                        .w(px(190.))
                        .flex_shrink_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .child(label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .rounded_md()
                        .border_1()
                        .border_color(if valid {
                            hsla(0.0, 0.0, 1.0, 0.0)
                        } else {
                            DANGER
                        })
                        .child(Input::new(input).small().w_full().cleanable(false)),
                )
                .child(
                    div()
                        .w(px(52.))
                        .flex_shrink_0()
                        .text_size(px(10.5))
                        .text_color(DANGER)
                        .when(!valid, |el| el.child("Invalid"))
                        .when(valid, |el| el.child("")),
                )
                .into_any_element()
        })
        .collect::<Vec<_>>();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(
            div()
                .px(px(18.))
                .pb(px(8.))
                .text_size(px(11.5))
                .text_color(TEXT_MUTED)
                .child(
                    "Use chords like space, f, shift-v or ctrl-u. Invalid or empty chords block saving.",
                ),
        )
        .child(
            div()
                .id("settings-shortcuts-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(3.))
                .px(px(18.))
                .pb(px(10.))
                .children(rows),
        )
        .into_any_element()
}

fn render_settings(
    view: &PlayerView,
    modal: &SettingsModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let _ = view;
    let tabs = [
        (SettingsTab::Playback, "Playback"),
        (SettingsTab::Subtitles, "Subtitles"),
        (SettingsTab::Shortcuts, "Shortcuts"),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (tab, label))| {
        let active = modal.tab == tab;
        choice_button(("settings-tab", index), label, active).on_click(cx.listener(
            move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.tab = tab;
                }
                cx.notify();
            },
        ))
    })
    .collect::<Vec<_>>();

    let tab_content = match modal.tab {
        SettingsTab::Playback => render_playback_tab(modal, cx),
        SettingsTab::Subtitles => render_subtitles_tab(modal, cx),
        SettingsTab::Shortcuts => render_shortcuts_tab(modal, cx),
    };

    let body = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .px(px(18.))
                .pb(px(2.))
                .children(tabs),
        )
        .child(tab_content)
        .into_any_element();

    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button("settings-reset", "Reset Defaults", false).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.reset_settings_modal(window, cx);
                },
            )),
        )
        .child(div().ml_auto())
        .child(
            modal_button("settings-cancel", "Cancel", false).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close_modal(window, cx);
                },
            )),
        )
        .child(
            modal_button("settings-save", "Save & Apply", true).on_click(cx.listener(
                |this, _, window, cx| {
                    cx.stop_propagation();
                    this.save_settings_modal(window, cx);
                },
            )),
        )
        .into_any_element();

    modal_shell(
        "Settings",
        Some("Preferences are saved to config.toml"),
        660.0,
        Some(520.0),
        body,
        footer,
    )
}

/// Render the active modal overlay, if any. Called as a sibling of the main
/// `LuminaPlayer` key-context container.
pub(crate) fn render_modal(view: &PlayerView, cx: &mut Context<PlayerView>) -> Option<AnyElement> {
    let modal = view.modal.as_ref()?;
    let panel = match modal {
        Modal::OpenUrl(modal) => render_open_url(view, modal, cx),
        Modal::PlaylistName(modal) => render_playlist_name(modal, cx),
        Modal::BookmarkLabel(modal) => render_bookmark_label(modal, cx),
        Modal::Settings(modal) => render_settings(view, modal, cx),
    };
    let overlay = div()
        .id("lumina-modal-overlay")
        .track_focus(&view.modal_focus_handle)
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x000000b8))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _, _, cx| cx.stop_propagation()),
        )
        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "escape" | "esc") {
                this.close_modal(window, cx);
                cx.stop_propagation();
            }
        }))
        .child(panel);
    Some(overlay.into_any_element())
}

impl PlayerView {
    pub(crate) fn open_url_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://example.com/stream.m3u8"));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_open_url(false, window, cx);
                }
            });
        self.modal = Some(Modal::OpenUrl(OpenUrlModal {
            input: input.clone(),
            _subscription: subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn open_playlist_name_modal(
        &mut self,
        purpose: PlaylistNamePurpose,
        initial_name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let placeholder = match purpose {
            PlaylistNamePurpose::SaveQueue => "Playlist name",
            PlaylistNamePurpose::Create => "New playlist name",
            PlaylistNamePurpose::Rename(_) => "Playlist name",
        };
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(placeholder);
            if let Some(name) = initial_name {
                state = state.default_value(name);
            }
            state
        });
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_playlist_name(window, cx);
                }
            });
        self.modal = Some(Modal::PlaylistName(PlaylistNameModal {
            purpose,
            input: input.clone(),
            _subscription: subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn open_bookmark_label_modal(
        &mut self,
        bookmark_id: i64,
        initial_label: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Bookmark label");
            if !initial_label.is_empty() {
                state = state.default_value(initial_label);
            }
            state
        });
        let subscription =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_bookmark_label(window, cx);
                }
            });
        self.modal = Some(Modal::BookmarkLabel(BookmarkLabelModal {
            bookmark_id,
            input: input.clone(),
            _subscription: subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn submit_bookmark_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (bookmark_id, value) = match self.modal.as_ref() {
            Some(Modal::BookmarkLabel(modal)) => (
                modal.bookmark_id,
                modal.input.read(cx).value().trim().to_string(),
            ),
            _ => return,
        };
        if value.is_empty() {
            self.osd
                .show("Bookmark label cannot be empty", Instant::now());
            cx.notify();
            return;
        }
        self.close_modal(window, cx);
        let events = self.controller.rename_bookmark(bookmark_id, value);
        self.apply_and_show(events, cx);
    }

    pub(crate) fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        let config = self.controller.config().clone();
        let subtitle_font = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Noto Sans CJK SC")
                .default_value(config.subtitles.font.clone())
        });
        let mut subscriptions = Vec::new();
        subscriptions
            .push(cx.subscribe(&subtitle_font, |_this, _, _: &InputEvent, cx| cx.notify()));
        let resolved = config.resolved_keybindings();
        let shortcut_inputs = ACTION_LABELS
            .iter()
            .map(|(action, label)| {
                let chord = resolved.get(*action).cloned().unwrap_or_default();
                let input = cx.new(|cx| InputState::new(window, cx).default_value(chord));
                subscriptions
                    .push(cx.subscribe(&input, |_this, _, _: &InputEvent, cx| cx.notify()));
                (action.to_string(), label.to_string(), input)
            })
            .collect();
        self.modal = Some(Modal::Settings(SettingsModal {
            tab: SettingsTab::Playback,
            hwdec: config.hwdec,
            resume_playback: config.resume_playback,
            seek_thumbnails: config.seek_thumbnails,
            repeat_mode: config.default_repeat_mode,
            volume: config.volume,
            speed: config.speed,
            subtitle_auto_load: config.subtitles.auto_load,
            subtitle_font,
            subtitle_font_size: config.subtitles.font_size,
            subtitle_secondary_font_size: config.subtitles.secondary_font_size,
            subtitle_codepage: config.subtitles.codepage.clone(),
            subtitle_delay_step: config.subtitles.delay_step,
            screenshot_directory: config.screenshots.directory.clone(),
            screenshot_format: config.screenshots.format,
            shortcut_inputs,
            _subscriptions: subscriptions,
        }));
        window.focus(&self.modal_focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn pick_screenshot_folder(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(folder) = lumina_platform::dialog::pick_folder().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.screenshot_directory = Some(folder);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn submit_open_url(
        &mut self,
        enqueue: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = match self.modal.as_ref() {
            Some(Modal::OpenUrl(modal)) => modal.input.read(cx).value().trim().to_string(),
            _ => return,
        };
        self.close_modal(window, cx);
        let events = self.controller.open_url(&value, enqueue);
        self.apply_and_show(events, cx);
    }

    pub(crate) fn submit_playlist_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (value, purpose) = match self.modal.as_ref() {
            Some(Modal::PlaylistName(modal)) => (
                modal.input.read(cx).value().trim().to_string(),
                modal.purpose,
            ),
            _ => return,
        };
        if value.is_empty() {
            self.osd
                .show("Playlist name cannot be empty", Instant::now());
            cx.notify();
            return;
        }
        self.close_modal(window, cx);
        let events = match purpose {
            PlaylistNamePurpose::SaveQueue => self.controller.save_queue_as_playlist(&value),
            PlaylistNamePurpose::Create => self.controller.create_saved_playlist(&value),
            PlaylistNamePurpose::Rename(id) => self.controller.rename_saved_playlist(id, &value),
        };
        self.apply_and_show(events, cx);
    }

    pub(crate) fn reset_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = Config::default();
        let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
            return;
        };
        settings.hwdec = defaults.hwdec;
        settings.resume_playback = defaults.resume_playback;
        settings.seek_thumbnails = defaults.seek_thumbnails;
        settings.repeat_mode = defaults.default_repeat_mode;
        settings.volume = defaults.volume;
        settings.speed = defaults.speed;
        settings.subtitle_auto_load = defaults.subtitles.auto_load;
        settings.subtitle_font_size = defaults.subtitles.font_size;
        settings.subtitle_secondary_font_size = defaults.subtitles.secondary_font_size;
        settings.subtitle_codepage = defaults.subtitles.codepage.clone();
        settings.subtitle_delay_step = defaults.subtitles.delay_step;
        settings.screenshot_directory = defaults.screenshots.directory.clone();
        settings.screenshot_format = defaults.screenshots.format;
        settings.subtitle_font.update(cx, |state, cx| {
            state.set_value(defaults.subtitles.font.clone(), window, cx);
        });
        let resolved = defaults.resolved_keybindings();
        for (action, _label, input) in &settings.shortcut_inputs {
            let chord = resolved.get(action).cloned().unwrap_or_default();
            input.update(cx, |state, cx| state.set_value(chord, window, cx));
        }
        cx.notify();
    }

    pub(crate) fn save_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = default_keybindings();
        let mut next = self.controller.config().clone();
        let invalid_error = {
            let Some(Modal::Settings(settings)) = self.modal.as_ref() else {
                return;
            };
            let mut keybindings = BTreeMap::new();
            let mut error = None;
            for (action, label, input) in &settings.shortcut_inputs {
                let chord = input.read(cx).value().trim().to_string();
                if !keymap::validate_chord(&chord) {
                    error = Some(format!("Invalid shortcut for {label}: '{chord}'"));
                    break;
                }
                if defaults.get(action).map(String::as_str) != Some(chord.as_str()) {
                    keybindings.insert(action.clone(), chord);
                }
            }
            if error.is_none() {
                let font = settings.subtitle_font.read(cx).value().trim().to_string();
                next.hwdec = settings.hwdec;
                next.resume_playback = settings.resume_playback;
                next.seek_thumbnails = settings.seek_thumbnails;
                next.default_repeat_mode = settings.repeat_mode;
                next.volume = settings.volume;
                next.speed = settings.speed;
                next.subtitles.auto_load = settings.subtitle_auto_load;
                next.subtitles.font = font;
                next.subtitles.font_size = settings.subtitle_font_size;
                next.subtitles.secondary_font_size = settings.subtitle_secondary_font_size;
                next.subtitles.codepage = settings.subtitle_codepage.clone();
                next.subtitles.delay_step = settings.subtitle_delay_step;
                next.screenshots.directory = settings.screenshot_directory.clone();
                next.screenshots.format = settings.screenshot_format;
                next.keybindings = keybindings;
            }
            error
        };
        if let Some(error) = invalid_error {
            self.osd.show(error, Instant::now());
            self.controls_visible = true;
            cx.notify();
            return;
        }
        match self.controller.update_config(next) {
            Ok(events) => {
                let config = self.controller.config().clone();
                keymap::register(cx, &config);
                self.close_modal(window, cx);
                self.apply_and_show(events, cx);
            }
            Err(err) => {
                self.osd
                    .show(format!("Failed to save settings: {err}"), Instant::now());
                self.controls_visible = true;
                cx.notify();
            }
        }
    }
}
