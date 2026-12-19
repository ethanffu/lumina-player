//! Command palette (`Ctrl+Shift+P`): fuzzy search over shortcuts, profiles,
//! shader presets, tracks and settings tabs with live shortcut hints.

use super::*;
use crate::player::{MenuKind, plan_fullscreen_toggle};
use lumina_core::{BackendFeature, BookmarkExportFormat, Config, PlayerSnapshot};

pub(crate) struct CommandPaletteModal {
    pub input: Entity<InputState>,
    pub selected: usize,
    pub scroll_handle: ScrollHandle,
    pub _subscription: Subscription,
    pub _keystroke_subscription: Subscription,
}

const MAX_RENDERED_PALETTE_ITEMS: usize = 120;

fn rendered_palette_len(filtered_len: usize) -> usize {
    filtered_len.min(MAX_RENDERED_PALETTE_ITEMS)
}

fn clamp_palette_selection(selected: usize, filtered_len: usize) -> usize {
    let rendered = rendered_palette_len(filtered_len);
    if rendered == 0 {
        0
    } else {
        selected.min(rendered - 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaletteCategory {
    Action,
    Profile,
    ShaderPreset,
    AudioTrack,
    SubtitleTrack,
    Settings,
}

impl PaletteCategory {
    fn key(self) -> Key {
        match self {
            Self::Action => Key::CommandPaletteCategoryAction,
            Self::Profile => Key::CommandPaletteCategoryProfile,
            Self::ShaderPreset => Key::CommandPaletteCategoryShader,
            Self::AudioTrack => Key::CommandPaletteCategoryAudio,
            Self::SubtitleTrack => Key::CommandPaletteCategorySubtitle,
            Self::Settings => Key::CommandPaletteCategorySettings,
        }
    }

    fn label(self, locale: Locale) -> &'static str {
        i18n::translate(locale, self.key())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PaletteAction {
    Action(String),
    Profile(String),
    ShaderPreset(String),
    AudioTrack(Option<i64>),
    SubtitleTrack(Option<i64>),
    SettingsTab(SettingsTab),
    SaveProfile,
    OpenProfilesMenu,
    ExportBookmarks(BookmarkExportFormat),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommandPaletteEntry {
    pub category: PaletteCategory,
    pub title: String,
    pub subtitle: String,
    pub shortcut: String,
    pub search_text: String,
    pub action: PaletteAction,
}

/// Format a key chord for display in the palette (`ctrl-shift-p` -> `Ctrl+Shift+P`).
pub(crate) fn format_palette_chord(chord: &str) -> String {
    chord
        .split('-')
        .filter(|part| !part.trim().is_empty())
        .map(|part| match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_string(),
            "shift" => "Shift".to_string(),
            "alt" | "option" => "Alt".to_string(),
            "cmd" | "super" | "meta" => "Super".to_string(),
            "space" => "Space".to_string(),
            "escape" | "esc" => "Esc".to_string(),
            "backspace" => "Backspace".to_string(),
            "pageup" => "PageUp".to_string(),
            "pagedown" => "PageDown".to_string(),
            "left" => "Left".to_string(),
            "right" => "Right".to_string(),
            "up" => "Up".to_string(),
            "down" => "Down".to_string(),
            other if other.chars().count() == 1 => other.to_ascii_uppercase(),
            other => {
                let mut chars = other.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn subsequence_score(query: &str, candidate: &str) -> Option<u32> {
    let mut chars = candidate.char_indices();
    let mut first = None;
    let mut last = 0usize;
    for needle in query.chars() {
        let mut found = None;
        for (index, ch) in chars.by_ref() {
            if ch == needle {
                found = Some(index);
                break;
            }
        }
        let index = found?;
        if first.is_none() {
            first = Some(index);
        }
        last = index;
    }
    Some(
        last.saturating_sub(first.unwrap_or(0))
            .min(u32::MAX as usize) as u32,
    )
}

fn token_score(token: &str, entry: &CommandPaletteEntry) -> Option<(u8, u8, u32)> {
    let fields = [
        (0u8, entry.title.as_str()),
        (1u8, entry.search_text.as_str()),
        (2u8, entry.subtitle.as_str()),
    ];
    let mut best: Option<(u8, u8, u32)> = None;
    for (priority, field) in fields {
        let lower = field.to_lowercase();
        let score = if let Some(position) = lower.find(token) {
            Some((0u8, priority, position.min(u32::MAX as usize) as u32))
        } else {
            subsequence_score(token, &lower).map(|span| (1u8, priority, span))
        };
        if let Some(score) = score
            && best.is_none_or(|current| score < current)
        {
            best = Some(score);
        }
    }
    best
}

fn entry_score(query: &str, entry: &CommandPaletteEntry) -> Option<(u32, u32, u32)> {
    let tokens: Vec<&str> = query
        .split_whitespace()
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.is_empty() {
        return Some((0, 0, 0));
    }
    let mut kind_total = 0u32;
    let mut priority_total = 0u32;
    let mut position_total = 0u32;
    for token in tokens {
        let (kind, priority, position) = token_score(token, entry)?;
        kind_total += u32::from(kind);
        priority_total += u32::from(priority);
        position_total += position;
    }
    Some((kind_total, priority_total, position_total))
}

/// Filter and rank palette entries by case-insensitive substring or fuzzy
/// subsequence match. Empty queries preserve the original registration order.
pub(crate) fn filter_palette_indices(entries: &[CommandPaletteEntry], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..entries.len()).collect();
    }
    let mut scored: Vec<((u32, u32, u32), usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| entry_score(&query, entry).map(|score| (score, index)))
        .collect();
    scored.sort_by_key(|(score, index)| (*score, *index));
    scored.into_iter().map(|(_, index)| index).collect()
}

pub(crate) fn build_command_palette_entries(
    config: &Config,
    snapshot: &PlayerSnapshot,
    locale: Locale,
) -> Vec<CommandPaletteEntry> {
    let mut entries = Vec::new();
    let resolved = config.resolved_keybindings();
    let action_category = PaletteCategory::Action;
    let action_subtitle = action_category.label(locale).to_string();
    for (action, fallback_label) in ACTION_LABELS {
        if !capabilities::supports_action(&snapshot.capabilities, None, action) {
            continue;
        }
        let title = shortcut_label(locale, action)
            .map(str::to_string)
            .unwrap_or_else(|| (*fallback_label).to_string());
        let shortcut = resolved
            .get(*action)
            .map(|chord| format_palette_chord(chord))
            .unwrap_or_default();
        entries.push(CommandPaletteEntry {
            category: action_category,
            title,
            subtitle: action_subtitle.clone(),
            shortcut,
            search_text: format!("{action} {fallback_label}"),
            action: PaletteAction::Action((*action).to_string()),
        });
    }

    let profile_category = PaletteCategory::Profile;
    let profile_subtitle = profile_category.label(locale).to_string();
    for profile in &config.profiles {
        let detail = if profile.is_manual_only() {
            i18n::translate(locale, Key::ProfileManualOnly).to_string()
        } else {
            locale.fmt(
                Key::ProfileConditionsCount,
                &[&profile.specificity().to_string()],
            )
        };
        entries.push(CommandPaletteEntry {
            category: profile_category,
            title: i18n::profile_name_label(locale, &profile.name),
            subtitle: format!("{profile_subtitle} · {detail}"),
            shortcut: resolved
                .get("cycle_profile")
                .map(|chord| format_palette_chord(chord))
                .unwrap_or_default(),
            search_text: format!("profile {} {detail}", profile.name),
            action: PaletteAction::Profile(profile.name.clone()),
        });
    }

    let shader_category = PaletteCategory::ShaderPreset;
    let shader_subtitle = shader_category.label(locale).to_string();
    if capabilities::supports_feature_with_parity(
        &snapshot.capabilities,
        None,
        BackendFeature::GlslShaders,
    ) {
        for preset in &config.video.shader_presets {
            entries.push(CommandPaletteEntry {
                category: shader_category,
                title: preset.name.clone(),
                subtitle: shader_subtitle.clone(),
                shortcut: String::new(),
                search_text: format!("shader preset glsl {}", preset.name),
                action: PaletteAction::ShaderPreset(preset.name.clone()),
            });
        }
    }

    let audio_category = PaletteCategory::AudioTrack;
    if snapshot
        .capabilities
        .supports(BackendFeature::AudioTrackSelection)
    {
        for track in &snapshot.audio_tracks {
            let selected = snapshot.active_audio_track == Some(track.id);
            let subtitle = if selected {
                format!(
                    "{} · {}",
                    audio_category.label(locale),
                    i18n::translate(locale, Key::MediaSelected)
                )
            } else {
                audio_category.label(locale).to_string()
            };
            entries.push(CommandPaletteEntry {
                category: audio_category,
                title: i18n::track_label(locale, track),
                subtitle,
                shortcut: String::new(),
                search_text: format!(
                    "audio track {} {} {}",
                    track.id,
                    track.lang.as_deref().unwrap_or(""),
                    track.title.as_deref().unwrap_or("")
                ),
                action: PaletteAction::AudioTrack(Some(track.id)),
            });
        }
    }

    let subtitle_category = PaletteCategory::SubtitleTrack;
    if snapshot
        .capabilities
        .supports(BackendFeature::SubtitleTrackSelection)
    {
        for track in &snapshot.subtitle_tracks {
            let selected = snapshot.active_subtitle_track == Some(track.id);
            let subtitle = if selected {
                format!(
                    "{} · {}",
                    subtitle_category.label(locale),
                    i18n::translate(locale, Key::MediaSelected)
                )
            } else {
                subtitle_category.label(locale).to_string()
            };
            entries.push(CommandPaletteEntry {
                category: subtitle_category,
                title: i18n::track_label(locale, track),
                subtitle,
                shortcut: String::new(),
                search_text: format!(
                    "subtitle track {} {} {}",
                    track.id,
                    track.lang.as_deref().unwrap_or(""),
                    track.title.as_deref().unwrap_or("")
                ),
                action: PaletteAction::SubtitleTrack(Some(track.id)),
            });
        }
    }

    let settings_category = PaletteCategory::Settings;
    let settings_subtitle = settings_category.label(locale).to_string();
    for (tab, _) in SETTINGS_TABS {
        let title = i18n::translate(locale, tab.label_key()).to_string();
        entries.push(CommandPaletteEntry {
            category: settings_category,
            title: title.clone(),
            subtitle: settings_subtitle.clone(),
            shortcut: resolved
                .get("open_settings")
                .map(|chord| format_palette_chord(chord))
                .unwrap_or_default(),
            search_text: format!("settings tab {title}"),
            action: PaletteAction::SettingsTab(tab),
        });
    }

    entries.push(CommandPaletteEntry {
        category: PaletteCategory::Action,
        title: i18n::translate(locale, Key::CommandPaletteSaveProfile).to_string(),
        subtitle: action_subtitle,
        shortcut: String::new(),
        search_text: "save profile capture current playback settings".to_string(),
        action: PaletteAction::SaveProfile,
    });
    entries.push(CommandPaletteEntry {
        category: PaletteCategory::Action,
        title: i18n::translate(locale, Key::CommandPaletteProfilesMenu).to_string(),
        subtitle: PaletteCategory::Profile.label(locale).to_string(),
        shortcut: resolved
            .get("cycle_profile")
            .map(|chord| format_palette_chord(chord))
            .unwrap_or_default(),
        search_text: "playback profiles menu video quick switch".to_string(),
        action: PaletteAction::OpenProfilesMenu,
    });
    for format in BookmarkExportFormat::ALL {
        entries.push(CommandPaletteEntry {
            category: PaletteCategory::Action,
            title: i18n::bookmark_export_label(locale, format).to_string(),
            subtitle: i18n::translate(locale, Key::ExportBookmarks).to_string(),
            shortcut: String::new(),
            search_text: format!("export bookmarks {} {}", format.as_str(), format.label()),
            action: PaletteAction::ExportBookmarks(format),
        });
    }
    entries
}

pub(crate) fn render_command_palette(
    view: &PlayerView,
    modal: &CommandPaletteModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let config = view.controller.config();
    let snapshot = view.controller.snapshot();
    let entries = build_command_palette_entries(config, snapshot, locale);
    let query = modal.input.read(cx).value().trim().to_string();
    let filtered = filter_palette_indices(&entries, &query);
    let rendered_len = rendered_palette_len(filtered.len());
    let selected = clamp_palette_selection(modal.selected, filtered.len());

    let rows = if filtered.is_empty() {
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
                    .child(i18n::translate(locale, Key::CommandPaletteNoResults)),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(TEXT_MUTED)
                    .child(i18n::translate(locale, Key::CommandPaletteNoResultsHint)),
            )
            .into_any_element()
    } else {
        let rows = filtered
            .iter()
            .enumerate()
            .take(rendered_len)
            .map(|(position, entry_index)| {
                let entry = &entries[*entry_index];
                let is_selected = position == selected;
                let action = entry.action.clone();
                let mut row = div()
                    .id(("command-palette-row", position))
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
                        this.execute_palette_action(action.clone(), window, cx);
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
                            .child(entry.category.label(locale)),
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
                                    .child(entry.title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(10.5))
                                    .text_color(TEXT_MUTED)
                                    .child(entry.subtitle.clone()),
                            ),
                    );
                if !entry.shortcut.is_empty() {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded_md()
                            .bg(hsla(0.0, 0.0, 1.0, 0.07))
                            .text_size(px(10.))
                            .text_color(TEXT_MUTED)
                            .child(entry.shortcut.clone()),
                    );
                }
                row.into_any_element()
            })
            .collect::<Vec<_>>();
        div()
            .id("command-palette-scroll")
            .flex_1()
            .min_h(px(0.))
            .max_h(px(360.))
            .overflow_y_scroll()
            .track_scroll(&modal.scroll_handle)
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
                .items_center()
                .justify_between()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(locale.fmt(Key::CommandPaletteResults, &[&filtered.len().to_string()]))
                .child(i18n::translate(locale, Key::CommandPaletteHint)),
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
                "command-palette-close",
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
        i18n::translate(locale, Key::CommandPaletteTitle),
        Some(i18n::translate(locale, Key::CommandPaletteSubtitle)),
        660.0,
        None,
        body,
        footer,
        palette,
    )
}

/// Every command-palette shortcut action that has an explicit dispatcher arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaletteShortcut {
    PlayPause,
    SeekBackward,
    SeekForward,
    SeekBackwardLarge,
    SeekForwardLarge,
    VolumeUp,
    VolumeDown,
    Mute,
    Fullscreen,
    ExitFullscreen,
    SpeedDown,
    SpeedUp,
    SpeedReset,
    CycleSubtitle,
    CycleSecondarySubtitle,
    CycleAudio,
    SubtitleDelayDown,
    SubtitleDelayUp,
    Stats,
    ToggleSidebar,
    OpenFile,
    OpenUrl,
    OpenSettings,
    Next,
    Previous,
    Quit,
    ChapterPrev,
    ChapterNext,
    AbLoop,
    AbLoopClear,
    Screenshot,
    ScreenshotVideo,
    FrameStepForward,
    FrameStepBackward,
    AudioDelayDown,
    AudioDelayUp,
    RotateVideo,
    ToggleAlwaysOnTop,
    AddBookmark,
    ToggleBookmarks,
    ToggleLyrics,
    ToggleMiniPlayer,
    GlobalSearch,
    ToggleFavorite,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    CycleDeinterlace,
    SubtitleScaleUp,
    SubtitleScaleDown,
    ToggleSleepTimer,
    ToggleSubVisibility,
    SubSeekPrev,
    SubSeekNext,
    ToggleDeband,
    OpenMediaInfo,
    SkipChapter,
    CycleProfile,
    LyricsOffsetDown,
    LyricsOffsetUp,
    ToggleSentenceRepeat,
    CycleVideoCrop,
    ToggleDanmaku,
    OpenCommandPalette,
}

fn palette_shortcut_for_action(action: &str) -> Option<PaletteShortcut> {
    Some(match action {
        "play_pause" => PaletteShortcut::PlayPause,
        "seek_backward" => PaletteShortcut::SeekBackward,
        "seek_forward" => PaletteShortcut::SeekForward,
        "seek_backward_large" => PaletteShortcut::SeekBackwardLarge,
        "seek_forward_large" => PaletteShortcut::SeekForwardLarge,
        "volume_up" => PaletteShortcut::VolumeUp,
        "volume_down" => PaletteShortcut::VolumeDown,
        "mute" => PaletteShortcut::Mute,
        "fullscreen" => PaletteShortcut::Fullscreen,
        "exit_fullscreen" => PaletteShortcut::ExitFullscreen,
        "speed_down" => PaletteShortcut::SpeedDown,
        "speed_up" => PaletteShortcut::SpeedUp,
        "speed_reset" => PaletteShortcut::SpeedReset,
        "cycle_subtitle" => PaletteShortcut::CycleSubtitle,
        "cycle_secondary_subtitle" => PaletteShortcut::CycleSecondarySubtitle,
        "cycle_audio" => PaletteShortcut::CycleAudio,
        "subtitle_delay_down" => PaletteShortcut::SubtitleDelayDown,
        "subtitle_delay_up" => PaletteShortcut::SubtitleDelayUp,
        "stats" => PaletteShortcut::Stats,
        "toggle_sidebar" => PaletteShortcut::ToggleSidebar,
        "open_file" => PaletteShortcut::OpenFile,
        "open_url" => PaletteShortcut::OpenUrl,
        "open_settings" => PaletteShortcut::OpenSettings,
        "next" => PaletteShortcut::Next,
        "previous" => PaletteShortcut::Previous,
        "quit" => PaletteShortcut::Quit,
        "chapter_prev" => PaletteShortcut::ChapterPrev,
        "chapter_next" => PaletteShortcut::ChapterNext,
        "ab_loop" => PaletteShortcut::AbLoop,
        "ab_loop_clear" => PaletteShortcut::AbLoopClear,
        "screenshot" => PaletteShortcut::Screenshot,
        "screenshot_video" => PaletteShortcut::ScreenshotVideo,
        "frame_step_forward" => PaletteShortcut::FrameStepForward,
        "frame_step_backward" => PaletteShortcut::FrameStepBackward,
        "audio_delay_down" => PaletteShortcut::AudioDelayDown,
        "audio_delay_up" => PaletteShortcut::AudioDelayUp,
        "rotate_video" => PaletteShortcut::RotateVideo,
        "toggle_always_on_top" => PaletteShortcut::ToggleAlwaysOnTop,
        "add_bookmark" => PaletteShortcut::AddBookmark,
        "toggle_bookmarks" => PaletteShortcut::ToggleBookmarks,
        "toggle_lyrics" => PaletteShortcut::ToggleLyrics,
        "toggle_mini_player" => PaletteShortcut::ToggleMiniPlayer,
        "global_search" => PaletteShortcut::GlobalSearch,
        "toggle_favorite" => PaletteShortcut::ToggleFavorite,
        "zoom_in" => PaletteShortcut::ZoomIn,
        "zoom_out" => PaletteShortcut::ZoomOut,
        "zoom_reset" => PaletteShortcut::ZoomReset,
        "cycle_deinterlace" => PaletteShortcut::CycleDeinterlace,
        "subtitle_scale_up" => PaletteShortcut::SubtitleScaleUp,
        "subtitle_scale_down" => PaletteShortcut::SubtitleScaleDown,
        "toggle_sleep_timer" => PaletteShortcut::ToggleSleepTimer,
        "toggle_sub_visibility" => PaletteShortcut::ToggleSubVisibility,
        "sub_seek_prev" => PaletteShortcut::SubSeekPrev,
        "sub_seek_next" => PaletteShortcut::SubSeekNext,
        "toggle_deband" => PaletteShortcut::ToggleDeband,
        "open_media_info" => PaletteShortcut::OpenMediaInfo,
        "skip_chapter" => PaletteShortcut::SkipChapter,
        "cycle_profile" => PaletteShortcut::CycleProfile,
        "lyrics_offset_down" => PaletteShortcut::LyricsOffsetDown,
        "lyrics_offset_up" => PaletteShortcut::LyricsOffsetUp,
        "toggle_sentence_repeat" => PaletteShortcut::ToggleSentenceRepeat,
        "cycle_video_crop" => PaletteShortcut::CycleVideoCrop,
        "toggle_danmaku" => PaletteShortcut::ToggleDanmaku,
        "open_command_palette" => PaletteShortcut::OpenCommandPalette,
        _ => return None,
    })
}

/// Next surface handled by the Escape / exit-fullscreen action, in priority
/// order. An open HUD popup menu must close before fullscreen is exited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExitFullscreenTarget {
    CloseContextMenu,
    CloseOpenMenu,
    ExitFullscreen,
    CloseModal,
    ExitMiniPlayer,
    HideSidebar,
    HideStats,
    None,
}

#[allow(clippy::too_many_arguments)]
fn exit_fullscreen_target(
    context_menu_open: bool,
    open_menu_open: bool,
    is_fullscreen: bool,
    modal_open: bool,
    mini_mode: bool,
    sidebar_visible: bool,
    show_stats: bool,
) -> ExitFullscreenTarget {
    if context_menu_open {
        ExitFullscreenTarget::CloseContextMenu
    } else if open_menu_open {
        ExitFullscreenTarget::CloseOpenMenu
    } else if is_fullscreen {
        ExitFullscreenTarget::ExitFullscreen
    } else if modal_open {
        ExitFullscreenTarget::CloseModal
    } else if mini_mode {
        ExitFullscreenTarget::ExitMiniPlayer
    } else if sidebar_visible {
        ExitFullscreenTarget::HideSidebar
    } else if show_stats {
        ExitFullscreenTarget::HideStats
    } else {
        ExitFullscreenTarget::None
    }
}

impl PlayerView {
    pub(crate) fn open_command_palette_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let locale = self.locale;
        let placeholder = i18n::translate(locale, Key::CommandPalettePlaceholder);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.activate_command_palette_selection(window, cx);
                }
                InputEvent::Change => {
                    if let Some(Modal::CommandPalette(modal)) = &mut this.modal {
                        modal.selected = 0;
                        modal.scroll_handle.scroll_to_item(0);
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
            let handled = weak
                .update(cx, |this, cx| {
                    if !matches!(this.modal, Some(Modal::CommandPalette(_))) {
                        return false;
                    }
                    match key {
                        "escape" | "esc" => {
                            this.close_modal(window, cx);
                            true
                        }
                        "up" => {
                            let entries = build_command_palette_entries(
                                this.controller.config(),
                                this.controller.snapshot(),
                                this.locale,
                            );
                            let query = match this.modal.as_ref() {
                                Some(Modal::CommandPalette(modal)) => {
                                    modal.input.read(cx).value().trim().to_string()
                                }
                                _ => String::new(),
                            };
                            let filtered = filter_palette_indices(&entries, &query);
                            let rendered_len = rendered_palette_len(filtered.len());
                            if let Some(Modal::CommandPalette(modal)) = &mut this.modal {
                                modal.selected =
                                    clamp_palette_selection(modal.selected, filtered.len())
                                        .saturating_sub(1)
                                        .min(rendered_len.saturating_sub(1));
                                if rendered_len > 0 {
                                    modal.scroll_handle.scroll_to_item(modal.selected);
                                }
                            }
                            cx.notify();
                            true
                        }
                        "down" => {
                            let entries = build_command_palette_entries(
                                this.controller.config(),
                                this.controller.snapshot(),
                                this.locale,
                            );
                            let query = match this.modal.as_ref() {
                                Some(Modal::CommandPalette(modal)) => {
                                    modal.input.read(cx).value().trim().to_string()
                                }
                                _ => String::new(),
                            };
                            let filtered = filter_palette_indices(&entries, &query);
                            let rendered_len = rendered_palette_len(filtered.len());
                            if let Some(Modal::CommandPalette(modal)) = &mut this.modal
                                && rendered_len > 0
                            {
                                modal.selected =
                                    (clamp_palette_selection(modal.selected, filtered.len()) + 1)
                                        .min(rendered_len - 1);
                                modal.scroll_handle.scroll_to_item(modal.selected);
                            }
                            cx.notify();
                            true
                        }
                        "enter" => {
                            this.activate_command_palette_selection(window, cx);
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
        self.modal = Some(Modal::CommandPalette(CommandPaletteModal {
            input: input.clone(),
            selected: 0,
            scroll_handle: ScrollHandle::new(),
            _subscription: subscription,
            _keystroke_subscription: keystroke_subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn activate_command_palette_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = match self.modal.as_ref() {
            Some(Modal::CommandPalette(modal)) => modal.input.read(cx).value().trim().to_string(),
            _ => return,
        };
        let entries = build_command_palette_entries(
            self.controller.config(),
            self.controller.snapshot(),
            self.locale,
        );
        let filtered = filter_palette_indices(&entries, &query);
        let Some(Modal::CommandPalette(modal)) = self.modal.as_ref() else {
            return;
        };
        if filtered.is_empty() {
            return;
        }
        let selected = clamp_palette_selection(modal.selected, filtered.len());
        let action = entries[filtered[selected]].action.clone();
        self.execute_palette_action(action, window, cx);
    }

    fn execute_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(&action, PaletteAction::Action(id) if id == "open_command_palette") {
            self.close_modal(window, cx);
        }
        match action {
            PaletteAction::Action(id) => {
                if id == "open_command_palette" {
                    self.open_command_palette_modal(window, cx);
                } else {
                    self.run_palette_shortcut_action(&id, window, cx);
                }
            }
            PaletteAction::Profile(name) => {
                let events = self.controller.apply_profile(&name);
                self.apply_and_show(events, cx);
            }
            PaletteAction::ShaderPreset(name) => {
                if !self.supports_feature(BackendFeature::GlslShaders) {
                    self.show_feature_unavailable(BackendFeature::GlslShaders, cx);
                    return;
                }
                let events = self.controller.apply_shader_preset(&name);
                self.apply_and_show(events, cx);
                if !self.controller.snapshot().active_shaders.is_empty()
                    && self.is_software_renderer()
                {
                    self.osd.show(
                        i18n::translate(self.locale, Key::ShadersSoftwareNote),
                        Instant::now(),
                    );
                    cx.notify();
                }
            }
            PaletteAction::AudioTrack(id) => {
                if !self.supports_feature(BackendFeature::AudioTrackSelection) {
                    self.show_feature_unavailable(BackendFeature::AudioTrackSelection, cx);
                    return;
                }
                let events = self.controller.set_audio_track(id);
                self.apply_and_show(events, cx);
            }
            PaletteAction::SubtitleTrack(id) => {
                if !self.supports_feature(BackendFeature::SubtitleTrackSelection) {
                    self.show_feature_unavailable(BackendFeature::SubtitleTrackSelection, cx);
                    return;
                }
                let events = self.controller.set_subtitle_track(id);
                self.apply_and_show(events, cx);
            }
            PaletteAction::SettingsTab(tab) => {
                self.open_settings_modal_at(window, cx, tab);
            }
            PaletteAction::SaveProfile => {
                self.open_save_profile_modal(window, cx);
            }
            PaletteAction::OpenProfilesMenu => {
                self.open_hud_menu(MenuKind::Video, cx);
            }
            PaletteAction::ExportBookmarks(format) => {
                self.export_bookmarks_dialog(format, cx);
            }
        }
    }

    fn run_palette_shortcut_action(
        &mut self,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(feature) = capabilities::required_feature_for_action(action)
            && !self.supports_feature(feature)
        {
            self.show_feature_unavailable(feature, cx);
            return;
        }
        let Some(shortcut) = palette_shortcut_for_action(action) else {
            tracing::debug!(%action, "unmapped command palette action");
            return;
        };
        let events = match shortcut {
            PaletteShortcut::PlayPause => self.controller.toggle_pause(),
            PaletteShortcut::SeekBackward => self.controller.seek_relative(-5.0),
            PaletteShortcut::SeekForward => self.controller.seek_relative(5.0),
            PaletteShortcut::SeekBackwardLarge => self.controller.seek_relative(-30.0),
            PaletteShortcut::SeekForwardLarge => self.controller.seek_relative(30.0),
            PaletteShortcut::VolumeUp => {
                self.adjust_volume_guarded(lumina_core::backend::VOLUME_STEP)
            }
            PaletteShortcut::VolumeDown => {
                self.adjust_volume_guarded(-lumina_core::backend::VOLUME_STEP)
            }
            PaletteShortcut::Mute => self.controller.toggle_mute(),
            PaletteShortcut::Fullscreen => {
                let plan = plan_fullscreen_toggle(self.mini_mode);
                if plan.exit_mini_player {
                    self.exit_mini_player(window, cx);
                }
                window.toggle_fullscreen();
                if plan.show_controls {
                    self.show_controls(cx);
                }
                Vec::new()
            }
            PaletteShortcut::ExitFullscreen => {
                match exit_fullscreen_target(
                    self.context_menu.is_some(),
                    self.open_menu.is_some(),
                    window.is_fullscreen(),
                    self.modal.is_some(),
                    self.mini_mode,
                    self.sidebar_visible,
                    self.show_stats,
                ) {
                    ExitFullscreenTarget::CloseContextMenu => {
                        self.context_menu = None;
                        cx.notify();
                    }
                    ExitFullscreenTarget::CloseOpenMenu => {
                        self.open_menu = None;
                        cx.notify();
                    }
                    ExitFullscreenTarget::ExitFullscreen => {
                        window.toggle_fullscreen();
                        self.show_controls(cx);
                    }
                    ExitFullscreenTarget::CloseModal => self.close_modal(window, cx),
                    ExitFullscreenTarget::ExitMiniPlayer => self.exit_mini_player(window, cx),
                    ExitFullscreenTarget::HideSidebar => {
                        self.sidebar_visible = false;
                        self.clear_library_thumbnails(window);
                        cx.notify();
                    }
                    ExitFullscreenTarget::HideStats => {
                        self.show_stats = false;
                        cx.notify();
                    }
                    ExitFullscreenTarget::None => {}
                }
                Vec::new()
            }
            PaletteShortcut::SpeedDown => {
                self.adjust_speed_guarded(-lumina_core::backend::SPEED_STEP)
            }
            PaletteShortcut::SpeedUp => self.adjust_speed_guarded(lumina_core::backend::SPEED_STEP),
            PaletteShortcut::SpeedReset => self.controller.reset_speed(),
            PaletteShortcut::CycleSubtitle => self.controller.cycle_subtitle_track(),
            PaletteShortcut::CycleSecondarySubtitle => {
                self.controller.cycle_secondary_subtitle_track()
            }
            PaletteShortcut::CycleAudio => self.controller.cycle_audio_track(),
            PaletteShortcut::SubtitleDelayDown => {
                let step = self.controller.config().subtitles.delay_step;
                self.controller.adjust_subtitle_delay(-step)
            }
            PaletteShortcut::SubtitleDelayUp => {
                let step = self.controller.config().subtitles.delay_step;
                self.controller.adjust_subtitle_delay(step)
            }
            PaletteShortcut::Stats => {
                self.action_toggle_stats(cx);
                Vec::new()
            }
            PaletteShortcut::ToggleSidebar => {
                self.toggle_sidebar(window, cx);
                Vec::new()
            }
            PaletteShortcut::OpenFile => {
                self.open_file_dialog(cx);
                Vec::new()
            }
            PaletteShortcut::OpenUrl => {
                self.open_url_modal(window, cx);
                Vec::new()
            }
            PaletteShortcut::OpenSettings => {
                self.open_settings_modal(window, cx);
                Vec::new()
            }
            PaletteShortcut::Next => self.controller.next_track(),
            PaletteShortcut::Previous => self.controller.previous_track(),
            PaletteShortcut::Quit => {
                self.shutdown(Some(window));
                window.remove_window();
                cx.quit();
                Vec::new()
            }
            PaletteShortcut::ChapterPrev => self.controller.previous_chapter(),
            PaletteShortcut::ChapterNext => self.controller.next_chapter(),
            PaletteShortcut::AbLoop => self.controller.cycle_ab_loop(),
            PaletteShortcut::AbLoopClear => self.controller.clear_ab_loop(),
            PaletteShortcut::Screenshot => self
                .controller
                .take_screenshot(lumina_core::ScreenshotMode::Subtitles),
            PaletteShortcut::ScreenshotVideo => self
                .controller
                .take_screenshot(lumina_core::ScreenshotMode::Video),
            PaletteShortcut::FrameStepForward => self.controller.frame_step_forward(),
            PaletteShortcut::FrameStepBackward => self.controller.frame_step_backward(),
            PaletteShortcut::AudioDelayDown => self
                .controller
                .adjust_audio_delay(-lumina_core::backend::AUDIO_DELAY_STEP_SECS),
            PaletteShortcut::AudioDelayUp => self
                .controller
                .adjust_audio_delay(lumina_core::backend::AUDIO_DELAY_STEP_SECS),
            PaletteShortcut::RotateVideo => self.controller.rotate_video(),
            PaletteShortcut::ToggleAlwaysOnTop => {
                self.toggle_always_on_top(window, cx);
                Vec::new()
            }
            PaletteShortcut::AddBookmark => self.controller.add_bookmark(None),
            PaletteShortcut::ToggleBookmarks => {
                self.toggle_menu(MenuKind::Bookmarks, cx);
                Vec::new()
            }
            PaletteShortcut::ToggleLyrics => {
                self.action_toggle_lyrics(cx);
                Vec::new()
            }
            PaletteShortcut::ToggleMiniPlayer => {
                self.toggle_mini_player(window, cx);
                Vec::new()
            }
            PaletteShortcut::GlobalSearch => {
                self.open_global_search_modal(window, cx);
                Vec::new()
            }
            PaletteShortcut::ToggleFavorite => self.controller.toggle_current_favorite(),
            PaletteShortcut::ZoomIn => self
                .controller
                .adjust_video_zoom(lumina_core::VIDEO_ZOOM_STEP),
            PaletteShortcut::ZoomOut => self
                .controller
                .adjust_video_zoom(-lumina_core::VIDEO_ZOOM_STEP),
            PaletteShortcut::ZoomReset => self.controller.reset_video_zoom(),
            PaletteShortcut::CycleDeinterlace => self.controller.cycle_deinterlace(),
            PaletteShortcut::SubtitleScaleUp => self.controller.adjust_subtitle_scale(0.1),
            PaletteShortcut::SubtitleScaleDown => self.controller.adjust_subtitle_scale(-0.1),
            PaletteShortcut::ToggleSleepTimer => {
                self.toggle_menu(MenuKind::SleepTimer, cx);
                Vec::new()
            }
            PaletteShortcut::ToggleSubVisibility => self.controller.toggle_subtitle_visibility(),
            PaletteShortcut::SubSeekPrev => self.controller.seek_prev_subtitle(),
            PaletteShortcut::SubSeekNext => self.controller.seek_next_subtitle(),
            PaletteShortcut::ToggleDeband => self.controller.toggle_deband(),
            PaletteShortcut::OpenMediaInfo => {
                self.open_media_info_modal(window, cx);
                Vec::new()
            }
            PaletteShortcut::SkipChapter => self.controller.skip_active_chapter(),
            PaletteShortcut::CycleProfile => self.controller.cycle_profile(),
            PaletteShortcut::LyricsOffsetDown => {
                self.action_adjust_lyrics_offset(-0.5, cx);
                Vec::new()
            }
            PaletteShortcut::LyricsOffsetUp => {
                self.action_adjust_lyrics_offset(0.5, cx);
                Vec::new()
            }
            PaletteShortcut::ToggleSentenceRepeat => self.controller.toggle_sentence_repeat(),
            PaletteShortcut::CycleVideoCrop => self.controller.cycle_video_crop(),
            PaletteShortcut::ToggleDanmaku => {
                self.action_toggle_danmaku(cx);
                Vec::new()
            }
            PaletteShortcut::OpenCommandPalette => {
                self.open_command_palette_modal(window, cx);
                Vec::new()
            }
        };
        if !events.is_empty() {
            self.apply_and_show(events, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, search_text: &str) -> CommandPaletteEntry {
        CommandPaletteEntry {
            category: PaletteCategory::Action,
            title: title.to_string(),
            subtitle: "Action".to_string(),
            shortcut: String::new(),
            search_text: search_text.to_string(),
            action: PaletteAction::Action(title.to_lowercase().replace(' ', "_")),
        }
    }

    #[test]
    fn palette_filters_by_substring_and_fuzzy_subsequence() {
        let entries = vec![
            entry("Play / Pause", "play_pause"),
            entry("Toggle Debanding", "toggle_deband"),
            entry("Open Settings", "open_settings"),
            entry("HDR Cinema", "profile hdr cinema"),
        ];
        let indices = filter_palette_indices(&entries, "play");
        assert_eq!(indices, vec![0]);
        let indices = filter_palette_indices(&entries, "deband");
        assert_eq!(indices, vec![1]);
        // Fuzzy subsequence across words: "tgbd" -> Toggle DebanDing.
        let indices = filter_palette_indices(&entries, "tgbd");
        assert_eq!(indices, vec![1]);
        // Case-insensitive and empty query preserves registration order.
        assert_eq!(filter_palette_indices(&entries, ""), vec![0, 1, 2, 3]);
        assert_eq!(filter_palette_indices(&entries, "HDR"), vec![3]);
        assert!(filter_palette_indices(&entries, "zzzz").is_empty());
    }

    #[test]
    fn palette_ranks_title_substring_before_fuzzy() {
        let entries = vec![
            entry("Toggle Debanding", "toggle_deband"),
            entry("Playback Profiles", "profile playback"),
        ];
        let indices = filter_palette_indices(&entries, "play");
        assert_eq!(indices[0], 1);
        assert_eq!(format_palette_chord("ctrl-shift-p"), "Ctrl+Shift+P");
        assert_eq!(format_palette_chord("space"), "Space");
    }

    #[test]
    fn palette_offers_bookmark_export_actions_for_every_format() {
        let entries = build_command_palette_entries(
            &Config::default(),
            &PlayerSnapshot::default(),
            crate::i18n::Locale::En,
        );
        for format in BookmarkExportFormat::ALL {
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.action == PaletteAction::ExportBookmarks(format)),
                "missing command palette entry for {format}"
            );
        }
        let indices = filter_palette_indices(&entries, "export bookmarks csv");
        assert_eq!(indices.len(), 1);
        assert_eq!(
            entries[indices[0]].action,
            PaletteAction::ExportBookmarks(BookmarkExportFormat::Csv)
        );
    }

    #[test]
    fn every_action_label_has_a_palette_dispatcher() {
        for (action, _) in crate::modals::ACTION_LABELS {
            assert!(
                palette_shortcut_for_action(action).is_some(),
                "missing command palette dispatcher for {action}"
            );
        }
        assert_eq!(
            palette_shortcut_for_action("lyrics_offset_down"),
            Some(PaletteShortcut::LyricsOffsetDown)
        );
        assert_eq!(
            palette_shortcut_for_action("lyrics_offset_up"),
            Some(PaletteShortcut::LyricsOffsetUp)
        );
        assert_eq!(
            palette_shortcut_for_action("toggle_sentence_repeat"),
            Some(PaletteShortcut::ToggleSentenceRepeat)
        );
        assert_eq!(
            palette_shortcut_for_action("cycle_video_crop"),
            Some(PaletteShortcut::CycleVideoCrop)
        );
        assert_eq!(
            palette_shortcut_for_action("toggle_danmaku"),
            Some(PaletteShortcut::ToggleDanmaku)
        );
        assert_eq!(palette_shortcut_for_action("not_an_action"), None);
    }

    #[test]
    fn palette_lists_every_settings_tab_in_both_locales() {
        let config = Config::default();
        let snapshot = PlayerSnapshot::default();
        for locale in Locale::ALL {
            let entries = build_command_palette_entries(&config, &snapshot, locale);
            for (tab, _) in SETTINGS_TABS {
                let expected = i18n::translate(locale, tab.label_key());
                assert!(
                    entries.iter().any(|entry| {
                        entry.action == PaletteAction::SettingsTab(tab) && entry.title == expected
                    }),
                    "missing settings tab {tab:?} in {locale:?}"
                );
            }
        }
    }

    #[test]
    fn restricted_backend_hides_processing_actions_and_shader_presets() {
        let mut config = Config::default();
        config.video.shader_presets = vec![ShaderPreset {
            name: "Anime".into(),
            shaders: vec!["/tmp/a.glsl".into()],
        }];
        let desktop = PlayerSnapshot::default();
        let full_entries = build_command_palette_entries(&config, &desktop, Locale::En);
        assert!(
            full_entries
                .iter()
                .any(|entry| { entry.action == PaletteAction::Action("cycle_deinterlace".into()) })
        );
        assert!(
            full_entries
                .iter()
                .any(|entry| { entry.action == PaletteAction::Action("toggle_deband".into()) })
        );
        assert!(
            full_entries
                .iter()
                .any(|entry| { entry.action == PaletteAction::ShaderPreset("Anime".into()) })
        );

        let mut sw = PlayerSnapshot::default();
        sw.capabilities.features.retain(|feature| {
            !matches!(
                feature,
                BackendFeature::Visualizer
                    | BackendFeature::GlslShaders
                    | BackendFeature::ToneMapping
                    | BackendFeature::Deband
                    | BackendFeature::Interpolation
            )
        });
        let restricted = build_command_palette_entries(&config, &sw, Locale::En);
        assert!(
            restricted
                .iter()
                .any(|entry| { entry.action == PaletteAction::Action("cycle_deinterlace".into()) })
        );
        assert!(
            !restricted
                .iter()
                .any(|entry| { entry.action == PaletteAction::Action("toggle_deband".into()) })
        );
        assert!(
            !restricted
                .iter()
                .any(|entry| { entry.action == PaletteAction::ShaderPreset("Anime".into()) })
        );
        assert!(
            restricted
                .iter()
                .any(|entry| { entry.action == PaletteAction::Action("play_pause".into()) })
        );
        assert!(restricted.iter().any(|entry| {
            entry.action == PaletteAction::SettingsTab(crate::modals::SettingsTab::Video)
        }));
        assert!(filter_palette_indices(&restricted, "deband").is_empty());
    }

    #[test]
    fn palette_selection_clamps_to_rendered_row_count() {
        assert_eq!(clamp_palette_selection(0, 0), 0);
        assert_eq!(clamp_palette_selection(5, 3), 2);
        assert_eq!(clamp_palette_selection(130, 200), 119);
        assert_eq!(clamp_palette_selection(10, 200), 10);
    }

    #[test]
    fn palette_fullscreen_shortcut_uses_shared_toggle_plan() {
        assert_eq!(
            palette_shortcut_for_action("fullscreen"),
            Some(PaletteShortcut::Fullscreen)
        );
        assert_eq!(
            palette_shortcut_for_action("exit_fullscreen"),
            Some(PaletteShortcut::ExitFullscreen)
        );
        let mut mini_mode = false;
        let mut is_fullscreen = false;
        let first = plan_fullscreen_toggle(mini_mode);
        assert!(!first.exit_mini_player);
        assert!(first.show_controls);
        if first.exit_mini_player {
            mini_mode = false;
        }
        is_fullscreen = !is_fullscreen;
        assert!(is_fullscreen);

        let second = plan_fullscreen_toggle(mini_mode);
        assert!(!second.exit_mini_player);
        assert!(second.show_controls);
        is_fullscreen = !is_fullscreen;
        assert!(!is_fullscreen);

        mini_mode = true;
        let from_mini = plan_fullscreen_toggle(mini_mode);
        assert!(from_mini.exit_mini_player);
        assert!(from_mini.show_controls);
        if from_mini.exit_mini_player {
            mini_mode = false;
        }
        is_fullscreen = !is_fullscreen;
        assert!(!mini_mode);
        assert!(is_fullscreen);
    }

    #[test]
    fn open_hud_menu_closes_before_exiting_fullscreen() {
        assert_eq!(
            exit_fullscreen_target(false, true, true, true, false, true, true),
            ExitFullscreenTarget::CloseOpenMenu
        );
        assert_eq!(
            exit_fullscreen_target(false, false, true, true, false, true, true),
            ExitFullscreenTarget::ExitFullscreen
        );
        assert_eq!(
            exit_fullscreen_target(false, false, false, true, false, true, true),
            ExitFullscreenTarget::CloseModal
        );
        assert_eq!(
            exit_fullscreen_target(true, true, true, true, false, true, true),
            ExitFullscreenTarget::CloseContextMenu
        );
    }
}
