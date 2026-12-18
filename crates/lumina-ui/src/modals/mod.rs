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
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::switch::Switch;
use lumina_core::config::{ScreenshotConfig, default_keybindings, screenshot_dir};
// --- Profiles & Workflow ---
use lumina_core::PlaybackProfile;
use lumina_core::{
    AccentColor, AppThemeMode, AudioChannelMix, AudioNormalization, BackendFeature,
    ChapterSkipConfig, Config, CustomEqPreset, DeinterlaceMode, GaplessAudioMode, GlobalSearchHit,
    GlobalSearchKind, HwDecCapabilities, HwDecMode, Language, MediaKind, MediaSource,
    NetworkConfig, PlaybackCapabilities, PlaybackStatsSummary, RepeatMode, ReplayGainMode,
    ScreenshotFormat, ShaderPreset, SkipChapterMode, StreamQuality, ToneMappingMode,
    detect_ytdl_binary, discover_shader_files, format_duration, format_extra_mpv_options,
    format_speed, is_shader_path, parse_custom_headers, parse_extra_mpv_options,
    resolve_ytdl_playlist, shaders_dir,
};

use crate::capabilities;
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
mod settings_audio;
mod settings_network;
mod settings_playback;
mod settings_profiles;
mod settings_shortcuts;
mod settings_stats;
mod settings_subtitles;
mod settings_video;
// --- Subtitle Study Tools ---
mod subtitle_search;
// --- Profiles & Workflow ---
mod command_palette;
mod save_profile;

pub(crate) use dialogs::{
    render_bookmark_label, render_custom_smart_playlist, render_media_info, render_open_url,
    render_playlist_name, render_save_eq_preset, render_save_shader_preset,
};
// --- Audio Visuals, Tags & Groups ---
pub(crate) use edit_tags::render_edit_tags;
// --- Video Crop, Export & Danmaku ---
pub(crate) use export_clip::{ExportClipModal, render_export_clip};
pub(crate) use global_search::render_global_search;
pub(crate) use settings::render_settings;
pub(crate) use settings_appearance::render_appearance_tab;
pub(crate) use settings_audio::render_audio_tab;
pub(crate) use settings_network::render_network_tab;
pub(crate) use settings_playback::render_playback_tab;
pub(crate) use settings_shortcuts::{ACTION_LABELS, render_shortcuts_tab};
pub(crate) use settings_stats::render_stats_tab;
pub(crate) use settings_subtitles::render_subtitles_tab;
pub(crate) use settings_video::render_video_tab;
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
    Video,
    Audio,
    Subtitles,
    Network,
    Appearance,
    Shortcuts,
    Stats,
}

pub(crate) const SETTINGS_TABS: [(SettingsTab, Key); 8] = [
    (SettingsTab::Playback, Key::TabPlayback),
    (SettingsTab::Video, Key::TabVideo),
    (SettingsTab::Audio, Key::TabAudio),
    (SettingsTab::Subtitles, Key::TabSubtitles),
    (SettingsTab::Network, Key::TabNetwork),
    (SettingsTab::Appearance, Key::TabAppearance),
    (SettingsTab::Shortcuts, Key::TabShortcuts),
    (SettingsTab::Stats, Key::TabStats),
];

impl SettingsTab {
    pub(crate) const fn label_key(self) -> Key {
        match self {
            Self::Playback => Key::TabPlayback,
            Self::Video => Key::TabVideo,
            Self::Audio => Key::TabAudio,
            Self::Subtitles => Key::TabSubtitles,
            Self::Network => Key::TabNetwork,
            Self::Appearance => Key::TabAppearance,
            Self::Shortcuts => Key::TabShortcuts,
            Self::Stats => Key::TabStats,
        }
    }
}

/// The Video HUD "Manage Shaders..." entry routes directly to the Video tab.
pub(crate) const fn manage_shaders_settings_tab() -> SettingsTab {
    SettingsTab::Video
}

pub(crate) struct OpenUrlModal {
    pub input: Entity<InputState>,
    /// Draft quality selected in the modal; committed only on confirm.
    pub quality: StreamQuality,
    pub resolving: bool,
    /// Modal instance token used to discard resolvers after close/reopen.
    pub token: u64,
    /// Per-modal generation bumped by URL edits to discard stale resolver results.
    pub resolve_generation: u64,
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

/// Match preview computed from the current (unsaved) editor fields.
pub(crate) struct CustomSmartPlaylistPreview {
    pub titles: Vec<String>,
}

/// Folder choices and current selection shown in the smart playlist editor.
pub(crate) struct CustomSmartPlaylistFolders {
    pub available: Vec<lumina_core::LibraryFolder>,
    pub selected_ids: Vec<i64>,
}

/// Create/edit modal for a custom dynamic smart playlist rule.
pub(crate) struct CustomSmartPlaylistModal {
    /// `None` creates a new rule; `Some(id)` edits an existing rule.
    pub editing_id: Option<i64>,
    pub name_input: Entity<InputState>,
    pub query_input: Entity<InputState>,
    pub tag_input: Entity<InputState>,
    pub excluded_tags_input: Entity<InputState>,
    pub min_duration_input: Entity<InputState>,
    pub max_duration_input: Entity<InputState>,
    pub added_within_input: Entity<InputState>,
    pub min_play_count_input: Entity<InputState>,
    pub limit_input: Entity<InputState>,
    pub media_kind: lumina_core::SmartPlaylistMediaKind,
    pub watched: lumina_core::SmartPlaylistWatched,
    pub resume: lumina_core::SmartPlaylistResume,
    pub sort: lumina_core::SmartPlaylistSort,
    pub require_all_tags: bool,
    pub folder_scope: lumina_core::SmartPlaylistFolderScope,
    pub folders: Box<CustomSmartPlaylistFolders>,
    pub preview: Option<CustomSmartPlaylistPreview>,
    pub _subscriptions: Vec<Subscription>,
}

pub(crate) struct BookmarkLabelModal {
    pub bookmark_id: i64,
    pub label_input: Entity<InputState>,
    pub note_input: Entity<InputState>,
    pub _subscriptions: Vec<Subscription>,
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
    pub subtitle_border_color_input: Entity<InputState>,
    pub subtitle_bg_opacity: f32,
    pub subtitle_bold: bool,
    pub subtitle_override_ass: bool,
    pub screenshot_directory: Option<PathBuf>,
    pub screenshot_format: ScreenshotFormat,
    pub export_directory: Option<PathBuf>,
    pub export_ffmpeg_path_input: Entity<InputState>,
    pub audio_output_device_input: Entity<InputState>,
    pub eq_presets: Vec<CustomEqPreset>,
    // Network tab
    pub ytdl_enabled: bool,
    pub ytdl_path_input: Entity<InputState>,
    pub ytdl_quality: StreamQuality,
    pub proxy_input: Entity<InputState>,
    pub user_agent_input: Entity<InputState>,
    pub referrer_input: Entity<InputState>,
    pub headers_input: Entity<TextareaState>,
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
    pub profile_editor: Option<settings_profiles::ProfileEditorDraft>,
    pub hold_space_2x: bool,
    pub hold_speed: f64,
    // --- Library Watch, Grid, Gestures & Tray ---
    pub library_auto_watch: bool,
    pub input_swipe_seek: bool,
    pub input_pinch_zoom: bool,
    pub input_right_drag_gestures: bool,
    pub desktop_notifications: bool,
    pub close_to_tray: bool,
    pub extra_mpv_options_input: Entity<TextareaState>,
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

pub(crate) struct SaveEqPresetModal {
    pub input: Entity<InputState>,
    pub bands: [f32; 10],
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
    CustomSmartPlaylist(CustomSmartPlaylistModal),
    BookmarkLabel(BookmarkLabelModal),
    Settings(Box<SettingsModal>),
    GlobalSearch(GlobalSearchModal),
    MediaInfo(MediaInfoModal),
    SaveShaderPreset(SaveShaderPresetModal),
    SaveEqPreset(SaveEqPresetModal),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModalDismissKind {
    OpenUrl,
    PlaylistName,
    CustomSmartPlaylist,
    BookmarkLabel,
    Settings,
    GlobalSearch,
    MediaInfo,
    SaveShaderPreset,
    SaveEqPreset,
    EditAudioTags,
    SubtitleSearch,
    ExportClip,
    CommandPalette,
    SaveProfile,
}

impl ModalDismissKind {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 14] = [
        Self::OpenUrl,
        Self::PlaylistName,
        Self::CustomSmartPlaylist,
        Self::BookmarkLabel,
        Self::Settings,
        Self::GlobalSearch,
        Self::MediaInfo,
        Self::SaveShaderPreset,
        Self::SaveEqPreset,
        Self::EditAudioTags,
        Self::SubtitleSearch,
        Self::ExportClip,
        Self::CommandPalette,
        Self::SaveProfile,
    ];

    /// Only non-destructive inspection/launcher modals dismiss on a dimmed
    /// backdrop click. Input forms and save/export flows require explicit
    /// Cancel/Escape actions.
    pub(crate) const fn allows_backdrop_dismiss(self) -> bool {
        matches!(
            self,
            Self::MediaInfo | Self::CommandPalette | Self::GlobalSearch | Self::OpenUrl
        )
    }
}

impl ModalKind {
    pub(crate) const fn dismiss_kind(&self) -> ModalDismissKind {
        match self {
            Self::OpenUrl(_) => ModalDismissKind::OpenUrl,
            Self::PlaylistName(_) => ModalDismissKind::PlaylistName,
            Self::CustomSmartPlaylist(_) => ModalDismissKind::CustomSmartPlaylist,
            Self::BookmarkLabel(_) => ModalDismissKind::BookmarkLabel,
            Self::Settings(_) => ModalDismissKind::Settings,
            Self::GlobalSearch(_) => ModalDismissKind::GlobalSearch,
            Self::MediaInfo(_) => ModalDismissKind::MediaInfo,
            Self::SaveShaderPreset(_) => ModalDismissKind::SaveShaderPreset,
            Self::SaveEqPreset(_) => ModalDismissKind::SaveEqPreset,
            Self::EditAudioTags(_) => ModalDismissKind::EditAudioTags,
            Self::SubtitleSearch(_) => ModalDismissKind::SubtitleSearch,
            Self::ExportClip(_) => ModalDismissKind::ExportClip,
            Self::CommandPalette(_) => ModalDismissKind::CommandPalette,
            Self::SaveProfile(_) => ModalDismissKind::SaveProfile,
        }
    }

    pub(crate) fn allows_backdrop_dismiss(&self) -> bool {
        self.dismiss_kind().allows_backdrop_dismiss()
    }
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

/// Muted inline notice explaining why a control or section is omitted or disabled.
pub(crate) fn capability_hint(locale: Locale, key: Key) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(4.))
        .rounded_md()
        .bg(hsla(0.0, 0.0, 1.0, 0.05))
        .border_1()
        .border_color(BORDER)
        .text_size(px(10.5))
        .text_color(TEXT_MUTED)
        .child(i18n::translate(locale, key))
        .into_any_element()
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

/// Localized notice explaining where credential-bearing settings are stored.
fn secret_storage_note(locale: Locale) -> AnyElement {
    div()
        .rounded_md()
        .border_1()
        .border_color(BORDER)
        .bg(hsla(0.4, 0.35, 0.55, 0.10))
        .px(px(10.))
        .py(px(8.))
        .text_size(px(10.5))
        .text_color(TEXT_MUTED)
        .child(i18n::translate(locale, Key::SettingsSecretStorageNote))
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
        Modal::CustomSmartPlaylist(modal) => {
            render_custom_smart_playlist(modal, locale, palette, cx)
        }
        Modal::BookmarkLabel(modal) => render_bookmark_label(modal, locale, palette, cx),
        Modal::Settings(modal) => render_settings(view, modal, cx),
        Modal::GlobalSearch(modal) => render_global_search(view, modal, cx),
        Modal::MediaInfo(modal) => render_media_info(view, modal, locale, palette, cx),
        Modal::SaveShaderPreset(modal) => render_save_shader_preset(view, modal, cx),
        Modal::SaveEqPreset(modal) => render_save_eq_preset(view, modal, cx),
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
    let panel = div()
        .id("lumina-modal-panel")
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _, _, cx| cx.stop_propagation()),
        )
        .child(panel);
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
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                if this
                    .modal
                    .as_ref()
                    .is_some_and(Modal::allows_backdrop_dismiss)
                {
                    this.close_modal(window, cx);
                }
            }),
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
            Some(Modal::SaveEqPreset(modal)) if modal.return_to_settings.is_some() => true,
            _ => false,
        };
        if return_to_settings {
            let parent = match self.modal.take() {
                Some(Modal::SaveShaderPreset(modal)) => modal.return_to_settings,
                Some(Modal::SaveProfile(modal)) => modal.return_to_settings,
                Some(Modal::SaveEqPreset(modal)) => modal.return_to_settings,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_non_destructive_modals_dismiss_on_backdrop_click() {
        for kind in ModalDismissKind::ALL {
            let expected = matches!(
                kind,
                ModalDismissKind::MediaInfo
                    | ModalDismissKind::CommandPalette
                    | ModalDismissKind::GlobalSearch
                    | ModalDismissKind::OpenUrl
            );
            assert_eq!(
                kind.allows_backdrop_dismiss(),
                expected,
                "unexpected backdrop policy for {kind:?}"
            );
        }
        assert!(!ModalDismissKind::Settings.allows_backdrop_dismiss());
        assert!(!ModalDismissKind::ExportClip.allows_backdrop_dismiss());
        assert!(!ModalDismissKind::SaveEqPreset.allows_backdrop_dismiss());
        assert!(!ModalDismissKind::CustomSmartPlaylist.allows_backdrop_dismiss());
    }

    #[test]
    fn settings_tab_catalog_includes_all_tabs_and_routes_shaders_to_video() {
        assert_eq!(SETTINGS_TABS.len(), 8);
        assert_eq!(manage_shaders_settings_tab(), SettingsTab::Video);
        let mut unique = Vec::new();
        for (tab, key) in SETTINGS_TABS {
            assert!(!unique.contains(&tab));
            unique.push(tab);
            assert_eq!(tab.label_key(), key);
            for locale in Locale::ALL {
                assert!(!i18n::translate(locale, key).trim().is_empty());
            }
        }
        assert!(unique.contains(&SettingsTab::Playback));
        assert!(unique.contains(&SettingsTab::Video));
        assert!(unique.contains(&SettingsTab::Audio));
        assert_eq!(i18n::translate(Locale::ZhCn, Key::TabVideo), "视频");
        assert_eq!(i18n::translate(Locale::En, Key::TabAudio), "Audio");
    }
}
