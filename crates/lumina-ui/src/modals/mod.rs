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
    AnyElement, ClipboardItem, Context, Div, ElementId, Entity, FontWeight, IntoElement,
    MouseButton, ParentElement, ScrollHandle, StatefulInteractiveElement, Styled, Subscription,
    Window, div, hsla, px, rgb, rgba,
};
use gpui_component::Sizable;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use lumina_core::backend::SPEED_PRESETS;
use lumina_core::config::{ScreenshotConfig, default_keybindings, screenshot_dir};
// --- Profiles & Workflow ---
use lumina_core::PlaybackProfile;
use lumina_core::{
    AccentColor, AppThemeMode, AudioChannelMix, AudioNormalization, ChapterSkipConfig, Config,
    DeinterlaceMode, GaplessAudioMode, GlobalSearchHit, GlobalSearchKind, HwDecMode, Language,
    MediaSource, NetworkConfig, PlaybackStatsSummary, RepeatMode, ReplayGainMode, ScreenshotFormat,
    ShaderPreset, SkipChapterMode, StreamQuality, ToneMappingMode, detect_ytdl_binary,
    discover_shader_files, format_duration, format_extra_mpv_options, format_speed, is_shader_path,
    parse_custom_headers, parse_extra_mpv_options, resolve_ytdl_playlist, shaders_dir,
};

use crate::i18n::{self, Key, Locale, quality_label, shortcut_label};
use crate::keymap;
use crate::player::PlayerView;
use crate::theme::{UiPalette, accent_hsla, apply_theme_mode, palette};

const TEXT: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.92);
const TEXT_MUTED: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.55);
const DANGER: gpui::Hsla = hsla(0.0, 0.78, 0.64, 1.0);
const BORDER: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.14);

mod dialogs;
// --- Audio Visuals, Tags & Groups ---
use lumina_core::VisualizerMode;
mod edit_tags;
// --- Video Crop, Export & Danmaku ---
mod export_clip;
mod global_search;
mod settings;
mod settings_appearance;
mod settings_network;
mod settings_playback;
mod settings_shortcuts;
mod settings_stats;
mod settings_subtitles;
// --- Subtitle Study Tools ---
mod subtitle_search;
// --- Profiles & Workflow ---
mod command_palette;
mod save_profile;

pub(crate) use dialogs::{
    render_bookmark_label, render_media_info, render_open_url, render_playlist_name,
    render_save_shader_preset,
};
// --- Audio Visuals, Tags & Groups ---
pub(crate) use edit_tags::render_edit_tags;
// --- Video Crop, Export & Danmaku ---
pub(crate) use export_clip::{ExportClipModal, render_export_clip};
pub(crate) use global_search::render_global_search;
pub(crate) use settings::render_settings;
pub(crate) use settings_appearance::render_appearance_tab;
pub(crate) use settings_network::render_network_tab;
pub(crate) use settings_playback::render_playback_tab;
pub(crate) use settings_shortcuts::{ACTION_LABELS, render_shortcuts_tab};
pub(crate) use settings_stats::render_stats_tab;
pub(crate) use settings_subtitles::render_subtitles_tab;
// --- Subtitle Study Tools ---
pub(crate) use subtitle_search::{SubtitleSearchModal, render_subtitle_search};
// --- Profiles & Workflow ---
pub(crate) use command_palette::{CommandPaletteModal, render_command_palette};
pub(crate) use save_profile::{SaveProfileModal, render_save_profile};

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
    pub token: u64,
    pub ytdl_binary: Option<PathBuf>,
    pub _subscription: Subscription,
}

pub(crate) struct PlaylistNameModal {
    pub purpose: PlaylistNamePurpose,
    pub input: Entity<InputState>,
    /// Name awaiting explicit overwrite confirmation for Save Queue.
    pub pending_overwrite: Option<String>,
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
    pub deband: bool,
    pub interpolation: bool,
    pub active_shaders: Vec<String>,
    pub shader_presets: Vec<ShaderPreset>,
    pub discovered_shaders: Vec<PathBuf>,
    pub chapter_skip_mode: SkipChapterMode,
    pub chapter_skip_intro: Entity<InputState>,
    pub chapter_skip_outro: Entity<InputState>,
    pub preferred_audio_input: Entity<InputState>,
    pub preferred_subtitle_input: Entity<InputState>,
    pub audio_normalization: AudioNormalization,
    // --- Audiophile Engine ---
    pub replaygain_mode: ReplayGainMode,
    pub replaygain_preamp_db: f32,
    pub gapless_audio_mode: GaplessAudioMode,
    pub channel_mix: AudioChannelMix,
    pub crossfade_secs: f32,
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
    // --- Audio Visuals, Tags & Groups ---
    pub visualizer_mode: VisualizerMode,
    pub dynamic_audio_backdrop: bool,
    // Stats tab
    pub confirm_reset_stats: bool,
    pub cached_stats: PlaybackStatsSummary,
    pub ytdl_binary: Option<PathBuf>,
    pub shortcut_inputs: Vec<(String, String, Entity<InputState>)>,
    pub _subscriptions: Vec<Subscription>,
    // --- Subtitle Study Tools ---
    pub subtitle_secondary_color: String,
    pub subtitle_secondary_pos: u8,
    pub subtitle_secondary_scale: f32,
    pub subtitle_secondary_bold: bool,
    pub opensubtitles_api_key_input: Entity<InputState>,
    // --- Video Crop, Export & Danmaku ---
    pub danmaku_enabled: bool,
    pub danmaku_auto_discover: bool,
    pub danmaku_opacity: f32,
    pub danmaku_font_scale: f32,
    pub danmaku_region: lumina_core::DanmakuRegion,
    pub danmaku_scroll_duration: f64,
    pub danmaku_blocklist_input: Entity<InputState>,
    // --- Profiles & Workflow ---
    pub auto_profiles_enabled: bool,
    pub profiles: Vec<PlaybackProfile>,
    pub hold_space_2x: bool,
    pub hold_speed: f64,
    // --- Library Watch, Grid, Gestures & Tray ---
    pub library_auto_watch: bool,
    pub input_swipe_seek: bool,
    pub input_pinch_zoom: bool,
    pub input_right_drag_gestures: bool,
    pub desktop_notifications: bool,
    pub close_to_tray: bool,
    pub extra_mpv_options_input: Entity<InputState>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct GlobalSearchResults {
    pub query: String,
    pub hits: Vec<GlobalSearchHit>,
}

pub(crate) struct GlobalSearchModal {
    pub input: Entity<InputState>,
    pub filter: Option<GlobalSearchKind>,
    pub selected: usize,
    pub results: GlobalSearchResults,
    pub scroll_handle: ScrollHandle,
    pub _subscription: Subscription,
    pub _keystroke_subscription: Subscription,
}

pub(crate) struct MediaInfoModal {
    pub report: String,
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

pub(crate) struct SaveShaderPresetModal {
    pub input: Entity<InputState>,
    pub return_to_settings: Option<Box<SettingsModal>>,
    pub _subscription: Subscription,
}

// --- Audio Visuals, Tags & Groups ---
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EditTagsLoadState {
    Loading,
    Ready,
    Failed(String),
}

pub(crate) struct EditTagsModal {
    pub path: PathBuf,
    pub uri: String,
    pub title_input: Entity<InputState>,
    pub artist_input: Entity<InputState>,
    pub album_input: Entity<InputState>,
    pub year_input: Entity<InputState>,
    pub track_input: Entity<InputState>,
    pub artwork: Option<lumina_core::AudioArtwork>,
    pub existing_artwork: bool,
    pub artwork_changed: bool,
    pub cover_name: Option<String>,
    pub load_token: u64,
    pub cover_token: u64,
    pub load_state: EditTagsLoadState,
    pub _subscriptions: Vec<Subscription>,
}

pub(crate) enum ModalKind {
    OpenUrl(OpenUrlModal),
    PlaylistName(PlaylistNameModal),
    BookmarkLabel(BookmarkLabelModal),
    Settings(Box<SettingsModal>),
    GlobalSearch(GlobalSearchModal),
    MediaInfo(MediaInfoModal),
    SaveShaderPreset(SaveShaderPresetModal),
    // --- Audio Visuals, Tags & Groups ---
    EditAudioTags(Box<EditTagsModal>),
    // --- Subtitle Study Tools ---
    SubtitleSearch(SubtitleSearchModal),
    // --- Video Crop, Export & Danmaku ---
    ExportClip(ExportClipModal),
    // --- Profiles & Workflow ---
    CommandPalette(CommandPaletteModal),
    SaveProfile(SaveProfileModal),
}

pub(crate) type Modal = ModalKind;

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
        Modal::MediaInfo(modal) => render_media_info(view, modal, locale, palette, cx),
        Modal::SaveShaderPreset(modal) => render_save_shader_preset(view, modal, cx),
        // --- Audio Visuals, Tags & Groups ---
        Modal::EditAudioTags(modal) => render_edit_tags(view, modal, cx),
        // --- Subtitle Study Tools ---
        Modal::SubtitleSearch(modal) => render_subtitle_search(view, modal, cx),
        // --- Video Crop, Export & Danmaku ---
        Modal::ExportClip(modal) => render_export_clip(view, modal, cx),
        // --- Profiles & Workflow ---
        Modal::CommandPalette(modal) => render_command_palette(view, modal, cx),
        Modal::SaveProfile(modal) => render_save_profile(view, modal, cx),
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
    pub(crate) fn close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_settings = matches!(self.modal, Some(Modal::Settings(_)));
        // --- Video Crop, Export & Danmaku ---
        if let Some(Modal::ExportClip(modal)) = self.modal.as_ref()
            && modal.exporting
        {
            modal
                .cancel
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let return_to_settings = match self.modal.as_ref() {
            Some(Modal::SaveShaderPreset(modal)) if modal.return_to_settings.is_some() => true,
            Some(Modal::SaveProfile(modal)) if modal.return_to_settings.is_some() => true,
            _ => false,
        };
        if return_to_settings {
            let parent = match self.modal.take() {
                Some(Modal::SaveShaderPreset(modal)) => modal.return_to_settings,
                Some(Modal::SaveProfile(modal)) => modal.return_to_settings,
                _ => None,
            };
            if let Some(parent) = parent {
                self.modal = Some(Modal::Settings(parent));
                window.focus(&self.modal_focus_handle, cx);
                cx.notify();
                return;
            }
        }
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
}
