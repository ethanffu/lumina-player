//! In-app modal overlays: Open URL, playlist naming, Settings, Global Search
//! and bookmark labels.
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
use lumina_core::{
    AccentColor, AppThemeMode, AudioNormalization, Config, DeinterlaceMode, GlobalSearchHit,
    GlobalSearchKind, HwDecMode, Language, NetworkConfig, RepeatMode, ScreenshotFormat,
    StreamQuality, ToneMappingMode, detect_ytdl_binary, format_speed, parse_custom_headers,
    resolve_ytdl_playlist,
};

use crate::i18n::{self, Key, Locale, quality_label, shortcut_label};
use crate::keymap;
use crate::player::PlayerView;
use crate::theme::{UiPalette, accent_hsla, apply_theme_mode, palette};

const TEXT: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.92);
const TEXT_MUTED: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.55);
const DANGER: gpui::Hsla = hsla(0.0, 0.78, 0.64, 1.0);
const BORDER: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.14);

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
    ("toggle_mini_player", "Toggle Mini Player"),
    ("global_search", "Global Search"),
    ("toggle_favorite", "Toggle Favorite"),
    ("zoom_in", "Zoom In"),
    ("zoom_out", "Zoom Out"),
    ("zoom_reset", "Reset Zoom"),
    ("cycle_deinterlace", "Cycle Deinterlace"),
    ("subtitle_scale_up", "Subtitle Scale Up"),
    ("subtitle_scale_down", "Subtitle Scale Down"),
    ("toggle_sleep_timer", "Toggle Sleep Timer"),
];

const CODEPAGES: &[&str] = &["uchardet", "utf-8", "gb18030", "big5", "shift_jis"];
const DELAY_STEPS: &[f64] = &[0.05, 0.1, 0.25, 0.5];
const VOLUME_PRESETS: &[f64] = &[25.0, 50.0, 75.0, 100.0, 125.0, 150.0];
const CACHE_PRESETS: &[u32] = &[32, 64, 128, 256, 512];
const READAHEAD_PRESETS: &[u32] = &[15, 30, 60, 120];
const HUD_OPACITY_PRESETS: &[f32] = &[0.60, 0.75, 0.85, 0.95];
const HUD_AUTO_HIDE_PRESETS: &[f32] = &[1.5, 2.5, 4.0, 6.0];
const SUB_COLOR_PRESETS: &[(&str, Key, u32)] = &[
    ("#FFFFFF", Key::SubColorWhite, 0xffffff),
    ("#FFE066", Key::SubColorWarmYellow, 0xffe066),
    ("#7DD3FC", Key::SubColorSky, 0x7dd3fc),
    ("#86EFAC", Key::SubColorMint, 0x86efac),
];
const SUB_BORDER_SIZE_PRESETS: &[f32] = &[0.0, 1.5, 2.5, 4.0];
const SUB_BG_OPACITY_PRESETS: &[f32] = &[0.0, 0.35, 0.60, 0.80];
const SUB_SCALE_PRESETS: &[f32] = &[0.75, 1.0, 1.25, 1.5];
const SUB_POS_PRESETS: &[u8] = &[85, 92, 100];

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
    Network,
    Appearance,
    Shortcuts,
    Stats,
}

pub(crate) struct OpenUrlModal {
    pub input: Entity<InputState>,
    pub quality: StreamQuality,
    pub resolving: bool,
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
    pub deinterlace: DeinterlaceMode,
    pub tone_mapping: ToneMappingMode,
    pub audio_normalization: AudioNormalization,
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
    pub subtitle_scale: f32,
    pub subtitle_pos: u8,
    pub subtitle_color: String,
    pub subtitle_border_size: f32,
    pub subtitle_bg_opacity: f32,
    pub subtitle_bold: bool,
    pub subtitle_override_ass: bool,
    pub screenshot_directory: Option<PathBuf>,
    pub screenshot_format: ScreenshotFormat,
    // Network tab
    pub ytdl_enabled: bool,
    pub ytdl_path_input: Entity<InputState>,
    pub ytdl_quality: StreamQuality,
    pub proxy_input: Entity<InputState>,
    pub user_agent_input: Entity<InputState>,
    pub referrer_input: Entity<InputState>,
    pub headers_input: Entity<InputState>,
    pub cache_max_mib: u32,
    pub readahead_secs: u32,
    // Appearance tab
    pub language: Language,
    pub theme_mode: AppThemeMode,
    pub accent_color: AccentColor,
    pub hud_opacity: f32,
    pub hud_auto_hide_secs: f32,
    pub mini_player_always_on_top: bool,
    // Stats tab
    pub confirm_reset_stats: bool,
    pub shortcut_inputs: Vec<(String, String, Entity<InputState>)>,
    pub _subscriptions: Vec<Subscription>,
}

pub(crate) struct GlobalSearchModal {
    pub input: Entity<InputState>,
    pub filter: Option<GlobalSearchKind>,
    pub selected: usize,
    pub _subscription: Subscription,
    pub _keystroke_subscription: Subscription,
}

pub(crate) enum Modal {
    OpenUrl(OpenUrlModal),
    PlaylistName(PlaylistNameModal),
    BookmarkLabel(BookmarkLabelModal),
    Settings(Box<SettingsModal>),
    GlobalSearch(GlobalSearchModal),
}

fn modal_button(
    id: impl Into<ElementId>,
    label: impl Into<String>,
    primary: bool,
    palette: UiPalette,
) -> gpui::Stateful<Div> {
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
            palette.accent_border
        } else {
            BORDER
        })
        .bg(if primary {
            palette.accent_solid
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
                style.bg(palette.accent_solid_hover)
            } else {
                style.bg(hsla(0.0, 0.0, 1.0, 0.14))
            }
        })
        .child(label.into())
}

fn choice_button(
    id: impl Into<ElementId>,
    label: impl Into<String>,
    selected: bool,
    palette: UiPalette,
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
            palette.accent_border
        } else {
            BORDER
        })
        .when(selected, |el| el.bg(palette.accent_soft_bg))
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if selected { palette.accent } else { TEXT })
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
    palette: UiPalette,
) -> AnyElement {
    let mut panel = div()
        .flex()
        .flex_col()
        .w(px(width))
        .max_h(px(640.))
        .rounded_2xl()
        .bg(palette.modal_bg)
        .border_1()
        .border_color(palette.accent_border)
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
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let detected = detect_ytdl_binary(view.controller.config().network.ytdl_path.as_deref());
    let can_resolve =
        detected.is_some() && !modal.resolving && !modal.input.read(cx).value().trim().is_empty();

    let quality_buttons = StreamQuality::ALL
        .into_iter()
        .enumerate()
        .map(|(index, quality)| {
            let selected = modal.quality == quality;
            choice_button(
                ("open-url-quality", index),
                quality_label(locale, quality),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                if let Some(Modal::OpenUrl(modal)) = &mut this.modal {
                    modal.quality = quality;
                }
                this.apply_open_url_quality(quality);
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let detected_line = match &detected {
        Some(path) => locale.fmt(Key::SettingsYtdlDetected, &[&path.display().to_string()]),
        None => i18n::translate(locale, Key::SettingsYtdlNotFound).to_string(),
    };

    let resolving_label = if modal.resolving {
        i18n::translate(locale, Key::ResolvingPlaylist)
    } else {
        i18n::translate(locale, Key::ResolvePlaylistButton)
    };
    let mut resolve_button =
        modal_button("modal-open-url-resolve", resolving_label, false, palette);
    let mut resolve_enqueue_button = modal_button(
        "modal-open-url-resolve-enqueue",
        i18n::translate(locale, Key::ResolvePlaylistEnqueueButton),
        false,
        palette,
    );
    if can_resolve {
        resolve_button = resolve_button.on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.resolve_playlist_from_modal(false, window, cx);
        }));
        resolve_enqueue_button =
            resolve_enqueue_button.on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.resolve_playlist_from_modal(true, window, cx);
            }));
    } else {
        resolve_button = resolve_button.opacity(0.5);
        resolve_enqueue_button = resolve_enqueue_button.opacity(0.5);
    }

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
                .child(i18n::translate(locale, Key::OpenUrlHint)),
        )
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::StreamQualityLabel,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(quality_buttons),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .pt(px(2.))
                .child(resolve_button)
                .child(resolve_enqueue_button)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(TEXT_MUTED)
                        .child(detected_line),
                ),
        )
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            modal_button(
                "modal-open-url-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "modal-open-url-enqueue",
                i18n::translate(locale, Key::Enqueue),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_open_url(true, window, cx);
            })),
        )
        .child(
            modal_button(
                "modal-open-url-play",
                i18n::translate(locale, Key::PlayNow),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_open_url(false, window, cx);
            })),
        )
        .into_any_element();
    modal_shell(
        i18n::translate(locale, Key::OpenUrlTitle),
        Some(i18n::translate(locale, Key::OpenUrlSubtitle)),
        560.0,
        None,
        body,
        footer,
        palette,
    )
}

fn render_playlist_name(
    modal: &PlaylistNameModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let (title, hint, confirm_label) = match modal.purpose {
        PlaylistNamePurpose::SaveQueue => (
            i18n::translate(locale, Key::PlaylistSaveTitle),
            i18n::translate(locale, Key::PlaylistSaveHint),
            i18n::translate(locale, Key::Save),
        ),
        PlaylistNamePurpose::Create => (
            i18n::translate(locale, Key::PlaylistCreateTitle),
            i18n::translate(locale, Key::PlaylistCreateHint),
            i18n::translate(locale, Key::Create),
        ),
        PlaylistNamePurpose::Rename(_) => (
            i18n::translate(locale, Key::PlaylistRenameTitle),
            i18n::translate(locale, Key::PlaylistRenameHint),
            i18n::translate(locale, Key::Rename),
        ),
    };
    let body = div()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(px(11.5)).text_color(TEXT_MUTED).child(hint))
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
            modal_button(
                "modal-playlist-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button("modal-playlist-confirm", confirm_label, true, palette).on_click(
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.submit_playlist_name(window, cx);
                }),
            ),
        )
        .into_any_element();
    modal_shell(title, Some(hint), 460.0, None, body, footer, palette)
}

fn render_bookmark_label(
    modal: &BookmarkLabelModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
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
                .child(i18n::translate(locale, Key::BookmarkLabelHint)),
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
            modal_button(
                "modal-bookmark-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "modal-bookmark-confirm",
                i18n::translate(locale, Key::Rename),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_bookmark_label(window, cx);
            })),
        )
        .into_any_element();
    modal_shell(
        i18n::translate(locale, Key::BookmarkRenameTitle),
        Some(i18n::translate(locale, Key::BookmarkRenameSubtitle)),
        460.0,
        None,
        body,
        footer,
        palette,
    )
}

fn hwdec_label(locale: Locale, mode: HwDecMode) -> &'static str {
    match mode {
        HwDecMode::AutoSafe => i18n::translate(locale, Key::AutoSafe),
        HwDecMode::VaApi => i18n::translate(locale, Key::VaApi),
        HwDecMode::NvDec => i18n::translate(locale, Key::NvDec),
        HwDecMode::Vulkan => i18n::translate(locale, Key::VulkanVideo),
        HwDecMode::Off => i18n::translate(locale, Key::Software),
    }
}

fn render_playback_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let hwdec_modes = HwDecMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.hwdec == mode;
            choice_button(
                ("settings-hwdec", index),
                hwdec_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.hwdec = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let deinterlace_modes = DeinterlaceMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.deinterlace == mode;
            choice_button(
                ("settings-deinterlace", index),
                i18n::deinterlace_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.deinterlace = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let tone_mapping_modes = ToneMappingMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.tone_mapping == mode;
            choice_button(
                ("settings-tone-mapping", index),
                i18n::tone_mapping_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.tone_mapping = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let audio_norm_modes = AudioNormalization::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.audio_normalization == mode;
            choice_button(
                ("settings-audio-norm", index),
                i18n::audio_norm_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.audio_normalization = mode;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let repeat_modes = RepeatMode::ALL
        .into_iter()
        .enumerate()
        .map(|(index, mode)| {
            let selected = settings.repeat_mode == mode;
            choice_button(
                ("settings-repeat", index),
                i18n::repeat_label(locale, mode),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.repeat_mode = mode;
                }
                cx.notify();
            }))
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
                palette,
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
            choice_button(
                ("settings-speed", index),
                format_speed(preset),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.speed = preset;
                }
                cx.notify();
            }))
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
            choice_button(
                ("settings-screenshot-format", index),
                label,
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.screenshot_format = format;
                }
                cx.notify();
            }))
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
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsHardwareDecoding,
        )))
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
                        .child(i18n::translate(locale, Key::SettingsResumePlayback)),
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
                                .child(i18n::translate(locale, Key::SettingsSeekThumbnails)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::SettingsSeekThumbnailsHint)),
                        ),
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
        .child(section_label(i18n::translate(locale, Key::SettingsRepeat)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(repeat_modes),
        )
        .child(section_label(i18n::translate(locale, Key::SettingsVolume)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(volume_presets),
        )
        .child(section_label(i18n::translate(locale, Key::SettingsSpeed)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(speed_presets),
        )
        .child(section_label(i18n::translate(locale, Key::Deinterlace)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(deinterlace_modes),
        )
        .child(section_label(i18n::translate(locale, Key::HdrToneMapping)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(tone_mapping_modes),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::AudioNormalization,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(audio_norm_modes),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsScreenshots,
        )))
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
                            modal_button(
                                "settings-screenshot-browse",
                                i18n::translate(locale, Key::ChooseFolder),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.pick_screenshot_folder(cx);
                            })),
                        )
                        .child(
                            modal_button(
                                "settings-screenshot-default",
                                i18n::translate(locale, Key::Default),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(Modal::Settings(settings)) = &mut this.modal {
                                    settings.screenshot_directory = None;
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
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(TEXT_MUTED)
                                .child(i18n::translate(locale, Key::Format)),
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
    palette: UiPalette,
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
            modal_button(minus_id, "−", false, palette).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        down_apply(settings, (value - step).clamp(min, max));
                    }
                    cx.notify();
                },
            )),
        )
        .child(
            div()
                .w(px(42.))
                .flex()
                .justify_center()
                .text_size(px(12.5))
                .text_color(palette.accent)
                .child(format!("{value:.0}")),
        )
        .child(
            modal_button(plus_id, "+", false, palette).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        up_apply(settings, (value + step).clamp(min, max));
                    }
                    cx.notify();
                },
            )),
        )
        .into_any_element()
}

fn render_subtitles_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let codepages = CODEPAGES
        .iter()
        .copied()
        .enumerate()
        .map(|(index, codepage)| {
            let selected = settings.subtitle_codepage == codepage;
            choice_button(("settings-codepage", index), codepage, selected, palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.subtitle_codepage = codepage.to_string();
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();

    let delay_steps = DELAY_STEPS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, step)| {
            let selected = (settings.subtitle_delay_step - step).abs() < 1e-6;
            choice_button(
                ("settings-delay-step", index),
                format!("{step}s"),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_delay_step = step;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let primary_stepper = render_stepper(
        "settings-font-size-minus",
        "settings-font-size-plus",
        settings.subtitle_font_size,
        (2.0, 12.0, 160.0),
        palette,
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
        palette,
        cx,
        |settings, value| {
            settings.subtitle_secondary_font_size = value.clamp(10.0, 160.0);
        },
    );

    let color_swatches = SUB_COLOR_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, (hex, label_key, color_u32))| {
            let selected = settings.subtitle_color.eq_ignore_ascii_case(hex);
            div()
                .id(("settings-sub-color", index))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.subtitle_color = hex.to_string();
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(24.))
                        .rounded_full()
                        .bg(rgb(color_u32))
                        .border_2()
                        .border_color(if selected {
                            palette.accent
                        } else {
                            hsla(0.0, 0.0, 1.0, 0.22)
                        })
                        .when(selected, |el| el.shadow_lg()),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(if selected { TEXT } else { TEXT_MUTED })
                        .child(i18n::translate(locale, label_key)),
                )
                .into_any_element()
        })
        .collect::<Vec<_>>();

    let border_chips = SUB_BORDER_SIZE_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, size)| {
            let selected = (settings.subtitle_border_size - size).abs() < 0.05;
            let label = if size == 0.0 {
                "0".to_string()
            } else {
                format!("{size:.1}")
            };
            choice_button(("settings-sub-border", index), label, selected, palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.subtitle_border_size = size;
                    }
                    cx.notify();
                }),
            )
        })
        .collect::<Vec<_>>();

    let bg_opacity_chips = SUB_BG_OPACITY_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, opacity)| {
            let selected = (settings.subtitle_bg_opacity - opacity).abs() < 0.02;
            choice_button(
                ("settings-sub-bg-opacity", index),
                format!("{:.0}%", opacity * 100.0),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_bg_opacity = opacity;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let scale_chips = SUB_SCALE_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, scale)| {
            let selected = (settings.subtitle_scale - scale).abs() < 0.02;
            choice_button(
                ("settings-sub-scale", index),
                format!("{:.0}%", scale * 100.0),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_scale = scale;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let pos_chips = SUB_POS_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, pos)| {
            let selected = settings.subtitle_pos == pos;
            choice_button(
                ("settings-sub-pos", index),
                format!("{pos}%"),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.subtitle_pos = pos;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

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
                        .child(i18n::translate(locale, Key::SettingsAutoLoadSubs)),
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
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsSubtitleFont,
        )))
        .child(
            div()
                .w_full()
                .child(Input::new(&settings.subtitle_font).w_full().cleanable(true)),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsFontSizes,
        )))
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
                        .child(i18n::translate(locale, Key::SettingsPrimary)),
                )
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
                        .child(i18n::translate(locale, Key::SettingsSecondary)),
                )
                .child(secondary_stepper),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsCodepage,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(codepages),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsDelayStep,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(delay_steps),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsSubtitleColor,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(14.))
                .children(color_swatches),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsSubtitleBorderSize,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(border_chips),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsSubtitleBgOpacity,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(bg_opacity_chips),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsSubtitleScale,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(scale_chips),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsSubtitlePosition,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(pos_chips),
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
                        .child(i18n::translate(locale, Key::SettingsSubtitleBold)),
                )
                .child(
                    Switch::new("settings-sub-bold")
                        .checked(settings.subtitle_bold)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.subtitle_bold = *checked;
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
                        .text_size(px(12.5))
                        .text_color(TEXT)
                        .child(i18n::translate(locale, Key::SettingsSubtitleOverrideAss)),
                )
                .child(
                    Switch::new("settings-sub-override-ass")
                        .checked(settings.subtitle_override_ass)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.subtitle_override_ass = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}

fn render_network_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let custom_path = settings.ytdl_path_input.read(cx).value().trim().to_string();
    let configured = if custom_path.is_empty() {
        None
    } else {
        Some(PathBuf::from(custom_path))
    };
    let detected = detect_ytdl_binary(configured.as_deref());
    let status_text = match &detected {
        Some(path) => locale.fmt(Key::SettingsYtdlDetected, &[&path.display().to_string()]),
        None => i18n::translate(locale, Key::SettingsYtdlNotFound).to_string(),
    };
    let status_color = if detected.is_some() {
        hsla(0.42, 0.85, 0.62, 1.0)
    } else {
        DANGER
    };

    let quality_chips = StreamQuality::ALL
        .into_iter()
        .enumerate()
        .map(|(index, quality)| {
            let selected = settings.ytdl_quality == quality;
            choice_button(
                ("settings-ytdl-quality", index),
                quality_label(locale, quality),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.ytdl_quality = quality;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let cache_chips = CACHE_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, size)| {
            let selected = settings.cache_max_mib == size;
            choice_button(
                ("settings-cache", index),
                locale.fmt(Key::SettingsCachePreset, &[&size.to_string()]),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.cache_max_mib = size;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let readahead_chips = READAHEAD_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, secs)| {
            let selected = settings.readahead_secs == secs;
            choice_button(
                ("settings-readahead", index),
                locale.fmt(Key::SettingsReadaheadPreset, &[&secs.to_string()]),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.readahead_secs = secs;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let input_row = |label: &str, input: &Entity<InputState>| -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT)
                    .child(label.to_string()),
            )
            .child(
                div()
                    .w_full()
                    .child(Input::new(input).small().w_full().cleanable(true)),
            )
            .into_any_element()
    };

    div()
        .id("settings-panel-network")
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
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(TEXT)
                                .child(i18n::translate(locale, Key::SettingsYtdl)),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(status_color)
                                .child(status_text),
                        ),
                )
                .child(
                    Switch::new("settings-ytdl-enabled")
                        .checked(settings.ytdl_enabled)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.ytdl_enabled = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .child(input_row(
            i18n::translate(locale, Key::SettingsYtdlPath),
            &settings.ytdl_path_input,
        ))
        .child(section_label(i18n::translate(locale, Key::SettingsQuality)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(quality_chips),
        )
        .child(input_row(
            i18n::translate(locale, Key::SettingsProxy),
            &settings.proxy_input,
        ))
        .child(input_row(
            i18n::translate(locale, Key::SettingsUserAgent),
            &settings.user_agent_input,
        ))
        .child(input_row(
            i18n::translate(locale, Key::SettingsReferrer),
            &settings.referrer_input,
        ))
        .child(input_row(
            i18n::translate(locale, Key::SettingsHeaders),
            &settings.headers_input,
        ))
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsCacheSize,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(cache_chips),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsReadahead,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(readahead_chips),
        )
        .into_any_element()
}

fn render_appearance_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let language_chips = [
        (Language::System, Key::SettingsLanguageSystem),
        (Language::En, Key::SettingsLanguageEn),
        (Language::ZhCn, Key::SettingsLanguageZhCn),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (language, key))| {
        let selected = settings.language == language;
        choice_button(
            ("settings-language", index),
            i18n::translate(locale, key),
            selected,
            palette,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(Modal::Settings(settings)) = &mut this.modal {
                settings.language = language;
            }
            let next_locale = Locale::from_language(language);
            if next_locale != this.locale {
                this.locale = next_locale;
                this.refresh_placeholders(window, cx);
            }
            cx.notify();
        }))
    })
    .collect::<Vec<_>>();

    let theme_chips = [
        (AppThemeMode::System, Key::SettingsThemeSystem),
        (AppThemeMode::Dark, Key::SettingsThemeDark),
        (AppThemeMode::Light, Key::SettingsThemeLight),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (mode, key))| {
        let selected = settings.theme_mode == mode;
        choice_button(
            ("settings-theme-mode", index),
            i18n::translate(locale, key),
            selected,
            palette,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Modal::Settings(settings)) = &mut this.modal {
                settings.theme_mode = mode;
            }
            cx.notify();
        }))
    })
    .collect::<Vec<_>>();

    let accent_swatches = AccentColor::ALL
        .into_iter()
        .enumerate()
        .map(|(index, color)| {
            let selected = settings.accent_color == color;
            let label_key = match color {
                AccentColor::Sky => Key::AccentSky,
                AccentColor::Violet => Key::AccentViolet,
                AccentColor::Emerald => Key::AccentEmerald,
                AccentColor::Amber => Key::AccentAmber,
                AccentColor::Rose => Key::AccentRose,
                AccentColor::Coral => Key::AccentCoral,
            };
            div()
                .id(("settings-accent", index))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(3.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.accent_color = color;
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(26.))
                        .rounded_full()
                        .bg(accent_hsla(color))
                        .border_2()
                        .border_color(if selected {
                            hsla(0.0, 0.0, 1.0, 1.0)
                        } else {
                            hsla(0.0, 0.0, 1.0, 0.16)
                        })
                        .when(selected, |el| el.shadow_lg()),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(if selected { TEXT } else { TEXT_MUTED })
                        .child(i18n::translate(locale, label_key)),
                )
                .into_any_element()
        })
        .collect::<Vec<_>>();

    let opacity_chips = HUD_OPACITY_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, opacity)| {
            let selected = (settings.hud_opacity - opacity).abs() < 0.01;
            choice_button(
                ("settings-hud-opacity", index),
                format!("{:.0}%", opacity * 100.0),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.hud_opacity = opacity;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    let auto_hide_chips = HUD_AUTO_HIDE_PRESETS
        .iter()
        .copied()
        .enumerate()
        .map(|(index, secs)| {
            let selected = (settings.hud_auto_hide_secs - secs).abs() < 0.01;
            choice_button(
                ("settings-hud-auto-hide", index),
                format!("{secs:.1}s"),
                selected,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::Settings(settings)) = &mut this.modal {
                    settings.hud_auto_hide_secs = secs;
                }
                cx.notify();
            }))
        })
        .collect::<Vec<_>>();

    div()
        .id("settings-panel-appearance")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsLanguage,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(language_chips),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsThemeMode,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(theme_chips),
        )
        .child(section_label(i18n::translate(locale, Key::SettingsAccent)))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(14.))
                .children(accent_swatches),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsHudOpacity,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(opacity_chips),
        )
        .child(section_label(i18n::translate(
            locale,
            Key::SettingsHudAutoHide,
        )))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(auto_hide_chips),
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
                        .child(i18n::translate(locale, Key::SettingsMiniAlwaysOnTop)),
                )
                .child(
                    Switch::new("settings-mini-on-top")
                        .checked(settings.mini_player_always_on_top)
                        .on_change(cx.listener(|this, checked: &bool, _, cx| {
                            if let Some(Modal::Settings(settings)) = &mut this.modal {
                                settings.mini_player_always_on_top = *checked;
                            }
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}

fn render_shortcuts_tab(
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let rows = settings
        .shortcut_inputs
        .iter()
        .map(|(action, label, input)| {
            let chord = input.read(cx).value().trim().to_string();
            let valid = keymap::validate_chord(&chord);
            let display_label = shortcut_label(locale, action)
                .map(str::to_string)
                .unwrap_or_else(|| label.clone());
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
                        .child(display_label),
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
                        .when(!valid, |el| el.child(i18n::translate(locale, Key::Invalid)))
                        .when(valid, |el| el.child("")),
                )
                .into_any_element()
        })
        .collect::<Vec<_>>();
    let _ = palette;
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
                .child(i18n::translate(locale, Key::SettingsShortcutsHint)),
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

fn format_watch_duration(locale: Locale, secs: f64) -> String {
    let total = if secs.is_finite() && secs > 0.0 {
        secs.round() as u64
    } else {
        0
    };
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        locale.fmt(
            Key::StatsDurationHoursMins,
            &[&hours.to_string(), &minutes.to_string()],
        )
    } else if minutes > 0 {
        locale.fmt(
            Key::StatsDurationMinsSecs,
            &[&minutes.to_string(), &seconds.to_string()],
        )
    } else {
        locale.fmt(Key::StatsDurationSecs, &[&seconds.to_string()])
    }
}

fn stat_card(label: &str, value: String, palette: UiPalette) -> AnyElement {
    div()
        .w(px(148.))
        .px(px(12.))
        .py(px(10.))
        .rounded_lg()
        .bg(hsla(0.0, 0.0, 1.0, 0.05))
        .border_1()
        .border_color(BORDER)
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(palette.accent)
                .child(value),
        )
        .into_any_element()
}

fn render_stats_tab(
    view: &PlayerView,
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let stats = view.controller.playback_stats();
    let cards = vec![
        stat_card(
            i18n::translate(locale, Key::StatsSummaryWatchTime),
            format_watch_duration(locale, stats.total_watch_secs),
            palette,
        ),
        stat_card(
            i18n::translate(locale, Key::StatsSummaryTotalPlays),
            stats.total_plays.to_string(),
            palette,
        ),
        stat_card(
            i18n::translate(locale, Key::StatsSummaryUniqueItems),
            stats.unique_items.to_string(),
            palette,
        ),
        stat_card(
            i18n::translate(locale, Key::StatsSummaryLibraryVideos),
            stats.library_videos.to_string(),
            palette,
        ),
        stat_card(
            i18n::translate(locale, Key::StatsSummaryLibraryAudios),
            stats.library_audios.to_string(),
            palette,
        ),
        stat_card(
            i18n::translate(locale, Key::StatsSummaryFavorites),
            stats.favorite_count.to_string(),
            palette,
        ),
        stat_card(
            i18n::translate(locale, Key::StatsSummaryBookmarks),
            stats.bookmark_count.to_string(),
            palette,
        ),
    ];

    let top_list = if stats.top_played.is_empty() {
        div()
            .py(px(14.))
            .text_size(px(12.))
            .text_color(TEXT_MUTED)
            .child(i18n::translate(locale, Key::StatsTopPlayedEmpty))
            .into_any_element()
    } else {
        let rows = stats
            .top_played
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let source = item.source();
                let title = if item.title.trim().is_empty() {
                    source.display_name()
                } else {
                    item.title.clone()
                };
                let plays_text = if item.play_count == 1 {
                    locale.fmt(Key::PlayCountOne, &[&item.play_count.to_string()])
                } else {
                    locale.fmt(Key::PlayCountMany, &[&item.play_count.to_string()])
                };
                let watch_text = format_watch_duration(locale, item.total_watch_secs);
                div()
                    .id(("settings-top-played", index))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded_md()
                    .bg(hsla(0.0, 0.0, 1.0, 0.04))
                    .border_1()
                    .border_color(BORDER)
                    .cursor_pointer()
                    .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.11)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_modal(window, cx);
                        let events = this.controller.open_source(source.clone());
                        this.apply_and_show(events, cx);
                    }))
                    .child(
                        div()
                            .w(px(22.))
                            .flex_shrink_0()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.accent)
                            .child(format!("#{}", index + 1)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(12.5))
                            .text_color(TEXT)
                            .child(title),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .text_color(TEXT_MUTED)
                            .child(format!("{plays_text} · {watch_text}")),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .children(rows)
            .into_any_element()
    };

    let reset_section = if settings.confirm_reset_stats {
        div()
            .pt(px(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(DANGER)
                    .child(i18n::translate(locale, Key::StatsResetConfirmPrompt)),
            )
            .child(
                modal_button(
                    "settings-stats-reset-cancel",
                    i18n::translate(locale, Key::Cancel),
                    false,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.confirm_reset_stats = false;
                    }
                    cx.notify();
                })),
            )
            .child(
                modal_button(
                    "settings-stats-reset-confirm",
                    i18n::translate(locale, Key::StatsResetConfirm),
                    false,
                    palette,
                )
                .border_color(DANGER)
                .text_color(DANGER)
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.confirm_reset_stats = false;
                    }
                    let events = this.controller.reset_watch_stats();
                    this.apply_and_show(events, cx);
                })),
            )
            .into_any_element()
    } else {
        div()
            .pt(px(8.))
            .flex()
            .flex_row()
            .justify_end()
            .child(
                modal_button(
                    "settings-stats-reset",
                    i18n::translate(locale, Key::StatsResetButton),
                    false,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.confirm_reset_stats = true;
                    }
                    cx.notify();
                })),
            )
            .into_any_element()
    };

    div()
        .id("settings-panel-stats")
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
                .flex_wrap()
                .gap(px(8.))
                .children(cards),
        )
        .child(section_label(i18n::translate(locale, Key::StatsTopPlayed)))
        .child(top_list)
        .child(reset_section)
        .into_any_element()
}

fn render_settings(
    view: &PlayerView,
    modal: &SettingsModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let tabs = [
        (SettingsTab::Playback, Key::TabPlayback),
        (SettingsTab::Subtitles, Key::TabSubtitles),
        (SettingsTab::Network, Key::TabNetwork),
        (SettingsTab::Appearance, Key::TabAppearance),
        (SettingsTab::Shortcuts, Key::TabShortcuts),
        (SettingsTab::Stats, Key::TabStats),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (tab, key))| {
        let active = modal.tab == tab;
        choice_button(
            ("settings-tab", index),
            i18n::translate(locale, key),
            active,
            palette,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Modal::Settings(settings)) = &mut this.modal {
                settings.tab = tab;
                if tab != SettingsTab::Stats {
                    settings.confirm_reset_stats = false;
                }
            }
            cx.notify();
        }))
    })
    .collect::<Vec<_>>();

    let tab_content = match modal.tab {
        SettingsTab::Playback => render_playback_tab(modal, locale, palette, cx),
        SettingsTab::Subtitles => render_subtitles_tab(modal, locale, palette, cx),
        SettingsTab::Network => render_network_tab(modal, locale, palette, cx),
        SettingsTab::Appearance => render_appearance_tab(modal, locale, palette, cx),
        SettingsTab::Shortcuts => render_shortcuts_tab(modal, locale, palette, cx),
        SettingsTab::Stats => render_stats_tab(view, modal, locale, palette, cx),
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
                .flex_wrap()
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
            modal_button(
                "settings-reset",
                i18n::translate(locale, Key::ResetDefaults),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.reset_settings_modal(window, cx);
            })),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "settings-cancel",
                i18n::translate(locale, Key::Cancel),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .child(
            modal_button(
                "settings-save",
                i18n::translate(locale, Key::SaveApply),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.save_settings_modal(window, cx);
            })),
        )
        .into_any_element();

    modal_shell(
        i18n::translate(locale, Key::SettingsTitle),
        Some(i18n::translate(locale, Key::SettingsSubtitle)),
        680.0,
        Some(560.0),
        body,
        footer,
        palette,
    )
}

fn filtered_global_hits(
    hits: Vec<GlobalSearchHit>,
    filter: Option<GlobalSearchKind>,
) -> Vec<GlobalSearchHit> {
    match filter {
        None => hits,
        Some(kind) => hits.into_iter().filter(|hit| hit.kind == kind).collect(),
    }
}

fn kind_label(locale: Locale, kind: GlobalSearchKind) -> &'static str {
    match kind {
        GlobalSearchKind::Queue => i18n::translate(locale, Key::GlobalSearchQueue),
        GlobalSearchKind::Library => i18n::translate(locale, Key::GlobalSearchLibrary),
        GlobalSearchKind::Favorite => i18n::translate(locale, Key::GlobalSearchFavorites),
        GlobalSearchKind::History => i18n::translate(locale, Key::GlobalSearchHistory),
        GlobalSearchKind::SavedPlaylist => i18n::translate(locale, Key::GlobalSearchSaved),
    }
}

fn render_global_search(
    view: &PlayerView,
    modal: &GlobalSearchModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let query = modal.input.read(cx).value().trim().to_string();
    let hits = filtered_global_hits(view.controller.global_search(&query), modal.filter);
    let selected = modal.selected.min(hits.len().saturating_sub(1));

    let filters = [
        (None, Key::All),
        (Some(GlobalSearchKind::Queue), Key::GlobalSearchQueue),
        (Some(GlobalSearchKind::Library), Key::GlobalSearchLibrary),
        (Some(GlobalSearchKind::Favorite), Key::GlobalSearchFavorites),
        (Some(GlobalSearchKind::History), Key::GlobalSearchHistory),
        (
            Some(GlobalSearchKind::SavedPlaylist),
            Key::GlobalSearchSaved,
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (kind, key))| {
        let active = modal.filter == kind;
        choice_button(
            ("global-search-filter", index),
            i18n::translate(locale, key),
            active,
            palette,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Modal::GlobalSearch(modal)) = &mut this.modal {
                modal.filter = kind;
                modal.selected = 0;
            }
            cx.notify();
        }))
    })
    .collect::<Vec<_>>();

    let rows = if hits.is_empty() {
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .py(px(28.))
            .text_center()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT)
                    .child(i18n::translate(locale, Key::GlobalSearchNoResults)),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(TEXT_MUTED)
                    .child(i18n::translate(locale, Key::GlobalSearchNoResultsHint)),
            )
            .into_any_element()
    } else {
        let rows = hits.iter().cloned().enumerate().map(|(index, hit)| {
            let is_selected = index == selected;
            let hit_clone = hit.clone();
            let hit_enqueue = hit.clone();
            let mut row = div()
                .id(("global-search-row", index))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(6.))
                .rounded_md()
                .cursor_pointer()
                .when(is_selected, |el| el.bg(palette.accent_soft_bg))
                .hover(move |style| style.bg(hsla(0.0, 0.0, 1.0, 0.08)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.play_global_search_hit(&hit_clone, false, window, cx);
                }))
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded_md()
                        .bg(palette.accent_soft_bg)
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.accent)
                        .child(kind_label(locale, hit.kind)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(1.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.5))
                                .font_weight(if is_selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(TEXT)
                                .child(if hit.title.trim().is_empty() {
                                    hit.uri.clone()
                                } else {
                                    hit.title.clone()
                                }),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(10.5))
                                .text_color(TEXT_MUTED)
                                .child(hit.subtitle.clone()),
                        ),
                );
            let hit_play = hit.clone();
            row = row
                .child(
                    modal_button(
                        ("global-search-play", index),
                        i18n::translate(locale, Key::Play),
                        false,
                        palette,
                    )
                    .h(px(24.))
                    .px(px(8.))
                    .text_size(px(10.5))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.play_global_search_hit(&hit_play, false, window, cx);
                    })),
                )
                .child(
                    modal_button(
                        ("global-search-enqueue", index),
                        i18n::translate(locale, Key::GlobalSearchEnqueue),
                        false,
                        palette,
                    )
                    .h(px(24.))
                    .px(px(8.))
                    .text_size(px(10.5))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.play_global_search_hit(&hit_enqueue, true, window, cx);
                    })),
                );
            row.into_any_element()
        });
        div()
            .id("global-search-scroll")
            .flex_1()
            .min_h(px(0.))
            .max_h(px(320.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(rows)
            .into_any_element()
    };

    let body = div()
        .px(px(18.))
        .pb(px(10.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .w_full()
                .child(Input::new(&modal.input).w_full().cleanable(true)),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .children(filters),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(locale.fmt(Key::GlobalSearchResults, &[&hits.len().to_string()]))
                .child(i18n::translate(locale, Key::GlobalSearchPlayHint)),
        )
        .child(rows)
        .into_any_element();
    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(div().ml_auto())
        .child(
            modal_button(
                "global-search-close",
                i18n::translate(locale, Key::Close),
                false,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.close_modal(window, cx);
            })),
        )
        .into_any_element();

    modal_shell(
        i18n::translate(locale, Key::GlobalSearchTitle),
        Some(i18n::translate(locale, Key::GlobalSearchSubtitle)),
        620.0,
        None,
        body,
        footer,
        palette,
    )
}

/// Render the active modal overlay, if any. Called as a sibling of the main
/// `LuminaPlayer` key-context container.
pub(crate) fn render_modal(view: &PlayerView, cx: &mut Context<PlayerView>) -> Option<AnyElement> {
    let modal = view.modal.as_ref()?;
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let panel = match modal {
        Modal::OpenUrl(modal) => render_open_url(view, modal, cx),
        Modal::PlaylistName(modal) => render_playlist_name(modal, locale, palette, cx),
        Modal::BookmarkLabel(modal) => render_bookmark_label(modal, locale, palette, cx),
        Modal::Settings(modal) => render_settings(view, modal, cx),
        Modal::GlobalSearch(modal) => render_global_search(view, modal, cx),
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
    fn apply_open_url_quality(&mut self, quality: StreamQuality) {
        let mut network = self.controller.config().network.clone();
        if network.ytdl_quality != quality {
            network.ytdl_quality = quality;
            let _ = self.controller.update_network_config(network);
        }
    }

    pub(crate) fn open_url_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        let locale = self.locale;
        let placeholder = i18n::translate(locale, Key::OpenUrlPlaceholder);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.submit_open_url(false, window, cx);
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );
        let quality = self.controller.config().network.ytdl_quality;
        self.modal = Some(Modal::OpenUrl(OpenUrlModal {
            input: input.clone(),
            quality,
            resolving: false,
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
        let locale = self.locale;
        let placeholder = match purpose {
            PlaylistNamePurpose::SaveQueue => i18n::translate(locale, Key::PlaylistNamePlaceholder),
            PlaylistNamePurpose::Create => i18n::translate(locale, Key::NewPlaylistNamePlaceholder),
            PlaylistNamePurpose::Rename(_) => i18n::translate(locale, Key::PlaylistNamePlaceholder),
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
        let locale = self.locale;
        let placeholder = i18n::translate(locale, Key::BookmarkLabelPlaceholder);
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(placeholder);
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
            self.osd.show(
                i18n::translate(self.locale, Key::BookmarkLabelEmpty),
                Instant::now(),
            );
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
        let locale = self.locale;
        let config = self.controller.config().clone();
        let subtitle_font = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Noto Sans CJK SC")
                .default_value(config.subtitles.font.clone())
        });
        let mut subscriptions = Vec::new();
        subscriptions
            .push(cx.subscribe(&subtitle_font, |_this, _, _: &InputEvent, cx| cx.notify()));

        let ytdl_path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsYtdlPathPlaceholder))
                .default_value(
                    config
                        .network
                        .ytdl_path
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )
        });
        let proxy_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsProxyPlaceholder))
                .default_value(config.network.proxy.clone().unwrap_or_default())
        });
        let user_agent_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsUserAgentPlaceholder))
                .default_value(config.network.user_agent.clone().unwrap_or_default())
        });
        let referrer_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsReferrerPlaceholder))
                .default_value(config.network.referrer.clone().unwrap_or_default())
        });
        let headers_initial = config
            .network
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect::<Vec<_>>()
            .join("; ");
        let headers_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::SettingsHeadersPlaceholder))
                .default_value(headers_initial)
        });
        for input in [
            &ytdl_path_input,
            &proxy_input,
            &user_agent_input,
            &referrer_input,
            &headers_input,
        ] {
            subscriptions.push(cx.subscribe(input, |_this, _, _: &InputEvent, cx| cx.notify()));
        }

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
        self.modal = Some(Modal::Settings(Box::new(SettingsModal {
            tab: SettingsTab::Playback,
            hwdec: config.hwdec,
            deinterlace: config.video.deinterlace,
            tone_mapping: config.video.tone_mapping,
            audio_normalization: config.audio.normalization,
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
            subtitle_scale: config.subtitles.scale,
            subtitle_pos: config.subtitles.pos,
            subtitle_color: config.subtitles.color.clone(),
            subtitle_border_size: config.subtitles.border_size,
            subtitle_bg_opacity: config.subtitles.bg_opacity,
            subtitle_bold: config.subtitles.bold,
            subtitle_override_ass: config.subtitles.override_ass,
            screenshot_directory: config.screenshots.directory.clone(),
            screenshot_format: config.screenshots.format,
            ytdl_enabled: config.network.ytdl_enabled,
            ytdl_path_input,
            ytdl_quality: config.network.ytdl_quality,
            proxy_input,
            user_agent_input,
            referrer_input,
            headers_input,
            cache_max_mib: config.network.cache_max_mib,
            readahead_secs: config.network.readahead_secs,
            language: config.appearance.language,
            theme_mode: config.appearance.theme_mode,
            accent_color: config.appearance.accent_color,
            hud_opacity: config.appearance.hud_opacity,
            hud_auto_hide_secs: config.appearance.hud_auto_hide_secs,
            mini_player_always_on_top: config.appearance.mini_player_always_on_top,
            confirm_reset_stats: false,
            shortcut_inputs,
            _subscriptions: subscriptions,
        })));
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
        let was_settings = matches!(self.modal, Some(Modal::Settings(_)));
        if self.modal.take().is_some() {
            if was_settings {
                let saved_locale =
                    Locale::from_language(self.controller.config().appearance.language);
                if self.locale != saved_locale {
                    self.locale = saved_locale;
                    self.refresh_placeholders(window, cx);
                }
            }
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
        if let Some(Modal::OpenUrl(modal)) = self.modal.as_ref() {
            let quality = modal.quality;
            self.apply_open_url_quality(quality);
        }
        self.close_modal(window, cx);
        let events = self.controller.open_url(&value, enqueue);
        self.apply_and_show(events, cx);
    }

    pub(crate) fn resolve_playlist_from_modal(
        &mut self,
        enqueue: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (url, quality) = match self.modal.as_ref() {
            Some(Modal::OpenUrl(modal)) => (
                modal.input.read(cx).value().trim().to_string(),
                modal.quality,
            ),
            _ => return,
        };
        if url.is_empty() {
            return;
        }
        self.apply_open_url_quality(quality);
        let network = self.controller.config().network.clone();
        let Some(binary) = detect_ytdl_binary(network.ytdl_path.as_deref()) else {
            self.osd.show(
                i18n::translate(self.locale, Key::SettingsYtdlNotFound),
                Instant::now(),
            );
            cx.notify();
            return;
        };
        if let Some(Modal::OpenUrl(modal)) = self.modal.as_mut() {
            modal.resolving = true;
        }
        cx.notify();
        let locale = self.locale;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { resolve_ytdl_playlist(&binary, &url, &network) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(Modal::OpenUrl(modal)) = this.modal.as_mut() {
                    modal.resolving = false;
                }
                match result {
                    Ok(items) => {
                        let count = items.len();
                        this.close_modal(window, cx);
                        let events = this.controller.open_resolved_items(items, enqueue);
                        this.apply_and_show(events, cx);
                        let key = if enqueue {
                            Key::PlaylistResolvedEnqueued
                        } else {
                            Key::PlaylistResolved
                        };
                        this.osd
                            .show(locale.fmt(key, &[&count.to_string()]), Instant::now());
                    }
                    Err(err) => {
                        this.osd.show(
                            locale.fmt(Key::PlaylistResolveFailed, &[&err.to_string()]),
                            Instant::now(),
                        );
                    }
                }
                this.controls_visible = true;
                this.last_mouse_activity = Instant::now();
                cx.notify();
            });
        })
        .detach();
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
            self.osd.show(
                i18n::translate(self.locale, Key::PlaylistNameEmpty),
                Instant::now(),
            );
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
        let locale = self.locale;
        let Some(Modal::Settings(settings)) = self.modal.as_mut() else {
            return;
        };
        settings.hwdec = defaults.hwdec;
        settings.deinterlace = defaults.video.deinterlace;
        settings.tone_mapping = defaults.video.tone_mapping;
        settings.audio_normalization = defaults.audio.normalization;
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
        settings.subtitle_scale = defaults.subtitles.scale;
        settings.subtitle_pos = defaults.subtitles.pos;
        settings.subtitle_color = defaults.subtitles.color.clone();
        settings.subtitle_border_size = defaults.subtitles.border_size;
        settings.subtitle_bg_opacity = defaults.subtitles.bg_opacity;
        settings.subtitle_bold = defaults.subtitles.bold;
        settings.subtitle_override_ass = defaults.subtitles.override_ass;
        settings.screenshot_directory = defaults.screenshots.directory.clone();
        settings.screenshot_format = defaults.screenshots.format;
        settings.ytdl_enabled = defaults.network.ytdl_enabled;
        settings.ytdl_quality = defaults.network.ytdl_quality;
        settings.cache_max_mib = defaults.network.cache_max_mib;
        settings.readahead_secs = defaults.network.readahead_secs;
        settings.language = defaults.appearance.language;
        settings.theme_mode = defaults.appearance.theme_mode;
        settings.accent_color = defaults.appearance.accent_color;
        settings.hud_opacity = defaults.appearance.hud_opacity;
        settings.hud_auto_hide_secs = defaults.appearance.hud_auto_hide_secs;
        settings.mini_player_always_on_top = defaults.appearance.mini_player_always_on_top;
        settings.subtitle_font.update(cx, |state, cx| {
            state.set_value(defaults.subtitles.font.clone(), window, cx);
        });
        settings.ytdl_path_input.update(cx, |state, cx| {
            state.set_value(
                defaults
                    .network
                    .ytdl_path
                    .as_ref()
                    .map(|path| path.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                window,
                cx,
            );
        });
        settings.proxy_input.update(cx, |state, cx| {
            state.set_value(
                defaults.network.proxy.clone().unwrap_or_default(),
                window,
                cx,
            );
        });
        settings.user_agent_input.update(cx, |state, cx| {
            state.set_value(
                defaults.network.user_agent.clone().unwrap_or_default(),
                window,
                cx,
            );
        });
        settings.referrer_input.update(cx, |state, cx| {
            state.set_value(
                defaults.network.referrer.clone().unwrap_or_default(),
                window,
                cx,
            );
        });
        settings.headers_input.update(cx, |state, cx| {
            state.set_value(String::new(), window, cx);
        });
        let resolved = defaults.resolved_keybindings();
        for (action, _label, input) in &settings.shortcut_inputs {
            let chord = resolved.get(action).cloned().unwrap_or_default();
            input.update(cx, |state, cx| state.set_value(chord, window, cx));
        }
        let next_locale = Locale::from_language(settings.language);
        if next_locale != locale {
            self.locale = next_locale;
            self.refresh_placeholders(window, cx);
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
                    error = Some(
                        self.locale
                            .fmt(Key::InvalidShortcut, &[label, &format!("'{chord}'")]),
                    );
                    break;
                }
                if defaults.get(action).map(String::as_str) != Some(chord.as_str()) {
                    keybindings.insert(action.clone(), chord);
                }
            }
            if error.is_none() {
                let font = settings.subtitle_font.read(cx).value().trim().to_string();
                next.hwdec = settings.hwdec;
                next.video.deinterlace = settings.deinterlace;
                next.video.tone_mapping = settings.tone_mapping;
                next.audio.normalization = settings.audio_normalization;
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
                next.subtitles.scale = settings.subtitle_scale;
                next.subtitles.pos = settings.subtitle_pos;
                next.subtitles.color = settings.subtitle_color.clone();
                next.subtitles.border_size = settings.subtitle_border_size;
                next.subtitles.bg_opacity = settings.subtitle_bg_opacity;
                next.subtitles.bold = settings.subtitle_bold;
                next.subtitles.override_ass = settings.subtitle_override_ass;
                next.screenshots.directory = settings.screenshot_directory.clone();
                next.screenshots.format = settings.screenshot_format;
                next.keybindings = keybindings;

                let ytdl_path = settings.ytdl_path_input.read(cx).value().trim().to_string();
                let proxy = settings.proxy_input.read(cx).value().trim().to_string();
                let user_agent = settings
                    .user_agent_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string();
                let referrer = settings.referrer_input.read(cx).value().trim().to_string();
                let headers_raw = settings.headers_input.read(cx).value().to_string();
                next.network = NetworkConfig {
                    ytdl_enabled: settings.ytdl_enabled,
                    ytdl_path: if ytdl_path.is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(ytdl_path))
                    },
                    ytdl_quality: settings.ytdl_quality,
                    proxy: (!proxy.is_empty()).then_some(proxy),
                    user_agent: (!user_agent.is_empty()).then_some(user_agent),
                    referrer: (!referrer.is_empty()).then_some(referrer),
                    headers: parse_custom_headers(&headers_raw),
                    cache_max_mib: settings.cache_max_mib,
                    readahead_secs: settings.readahead_secs,
                };
                next.appearance.language = settings.language;
                next.appearance.theme_mode = settings.theme_mode;
                next.appearance.accent_color = settings.accent_color;
                next.appearance.hud_opacity = settings.hud_opacity;
                next.appearance.hud_auto_hide_secs = settings.hud_auto_hide_secs;
                next.appearance.mini_player_always_on_top = settings.mini_player_always_on_top;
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
                apply_theme_mode(config.appearance.theme_mode, window, cx);
                self.locale = Locale::from_language(config.appearance.language);
                self.refresh_placeholders(window, cx);
                keymap::register(cx, &config);
                self.close_modal(window, cx);
                self.apply_and_show(events, cx);
            }
            Err(err) => {
                self.osd.show(
                    self.locale
                        .fmt(Key::FailedSaveSettings, &[&err.to_string()]),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
            }
        }
    }

    fn global_search_hits_for_modal(
        &self,
        cx: &Context<Self>,
        modal: &GlobalSearchModal,
    ) -> Vec<GlobalSearchHit> {
        let query = modal.input.read(cx).value().trim().to_string();
        filtered_global_hits(self.controller.global_search(&query), modal.filter)
    }

    fn activate_global_search_selection(
        &mut self,
        enqueue: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Modal::GlobalSearch(modal)) = self.modal.as_ref() else {
            return;
        };
        let hits = self.global_search_hits_for_modal(cx, modal);
        let selected = modal.selected.min(hits.len().saturating_sub(1));
        let Some(hit) = hits.get(selected).cloned() else {
            return;
        };
        self.play_global_search_hit(&hit, enqueue, window, cx);
    }

    pub(crate) fn play_global_search_hit(
        &mut self,
        hit: &GlobalSearchHit,
        enqueue: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_modal(window, cx);
        let events = if hit.kind == GlobalSearchKind::SavedPlaylist {
            match hit.playlist_id {
                Some(id) => {
                    if enqueue {
                        let items = self.controller.saved_playlist_items(id);
                        self.controller.open_resolved_items(items, true)
                    } else {
                        self.controller.load_saved_playlist(id)
                    }
                }
                None => Vec::new(),
            }
        } else if let Some(source) = hit.source.clone() {
            if enqueue {
                self.controller.enqueue_sources(vec![source])
            } else if hit.kind == GlobalSearchKind::Queue
                && let Some(index) = self.controller.playlist().index_of(&source)
            {
                self.controller.play_index(index)
            } else {
                self.controller.open_source(source)
            }
        } else {
            Vec::new()
        };
        self.apply_and_show(events, cx);
    }

    pub(crate) fn open_global_search_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.context_menu = None;
        let locale = self.locale;
        let placeholder = i18n::translate(locale, Key::GlobalSearchPlaceholder);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.activate_global_search_selection(false, window, cx);
                }
                InputEvent::Change => {
                    if let Some(Modal::GlobalSearch(modal)) = &mut this.modal {
                        modal.selected = 0;
                    }
                    cx.notify();
                }
                _ => {}
            },
        );
        let weak = cx.weak_entity();
        let keystroke_subscription = cx.intercept_keystrokes(move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            if !matches!(key, "up" | "down" | "enter" | "escape" | "esc") {
                return;
            }
            let shift = event.keystroke.modifiers.shift;
            let handled = weak
                .update(cx, |this, cx| {
                    if !matches!(this.modal, Some(Modal::GlobalSearch(_))) {
                        return false;
                    }
                    match key {
                        "escape" | "esc" => {
                            this.close_modal(window, cx);
                            true
                        }
                        "up" => {
                            if let Some(Modal::GlobalSearch(modal)) = &mut this.modal {
                                modal.selected = modal.selected.saturating_sub(1);
                            }
                            cx.notify();
                            true
                        }
                        "down" => {
                            let hits = match this.modal.as_ref() {
                                Some(Modal::GlobalSearch(modal)) => {
                                    let query = modal.input.read(cx).value().trim().to_string();
                                    filtered_global_hits(
                                        this.controller.global_search(&query),
                                        modal.filter,
                                    )
                                }
                                _ => Vec::new(),
                            };
                            if let Some(Modal::GlobalSearch(modal)) = &mut this.modal {
                                if !hits.is_empty() {
                                    modal.selected = (modal.selected + 1).min(hits.len() - 1);
                                }
                            }
                            cx.notify();
                            true
                        }
                        "enter" => {
                            this.activate_global_search_selection(shift, window, cx);
                            true
                        }
                        _ => false,
                    }
                })
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        });
        self.modal = Some(Modal::GlobalSearch(GlobalSearchModal {
            input: input.clone(),
            filter: None,
            selected: 0,
            _subscription: subscription,
            _keystroke_subscription: keystroke_subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }
}
