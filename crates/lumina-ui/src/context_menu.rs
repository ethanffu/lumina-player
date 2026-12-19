//! IINA-style floating dark context menu opened by right-clicking the video
//! or audio stage. Clamps inside the window viewport and exposes common
//! playback, open, bookmark, screenshot, track-menu and window actions.

use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Point, Size, StatefulInteractiveElement, Styled, Window, div, hsla,
    point, px, size,
};
use gpui_kit_assets::IconName;
use lumina_core::{BackendFeature, PlaybackStatus, ScreenshotMode};

use crate::capabilities;
use crate::i18n::{self, Key};
use crate::player::{MenuKind, PlayerView};
use crate::theme;

pub const CONTEXT_MENU_WIDTH: f32 = 240.0;
const CONTEXT_MENU_MARGIN: f32 = 8.0;
const CONTEXT_MENU_ROW_HEIGHT: f32 = 27.0;
const CONTEXT_MENU_HEADER_HEIGHT: f32 = 20.0;
const CONTEXT_MENU_SEPARATOR_HEIGHT: f32 = 9.0;
const CONTEXT_MENU_PADDING: f32 = 10.0;
const TEXT: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.90);
const TEXT_MUTED: gpui::Hsla = hsla(0.0, 0.0, 1.0, 0.45);

/// State of the floating stage context menu. `position` is already clamped
/// into the window viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContextMenuState {
    pub position: Point<Pixels>,
}

/// Clamp the menu's top-left corner so it stays inside the window viewport
/// with a small margin on every edge.
pub fn clamp_menu_position(
    anchor: Point<Pixels>,
    menu_size: Size<Pixels>,
    viewport: Size<Pixels>,
) -> Point<Pixels> {
    let max_x = (viewport.width.as_f32() - menu_size.width.as_f32() - CONTEXT_MENU_MARGIN)
        .max(CONTEXT_MENU_MARGIN);
    let max_y = (viewport.height.as_f32() - menu_size.height.as_f32() - CONTEXT_MENU_MARGIN)
        .max(CONTEXT_MENU_MARGIN);
    point(
        px(anchor.x.as_f32().clamp(CONTEXT_MENU_MARGIN, max_x)),
        px(anchor.y.as_f32().clamp(CONTEXT_MENU_MARGIN, max_y)),
    )
}

/// Conservative menu-size estimate used for viewport clamping. The rendered
/// panel is additionally capped to the viewport height and scrolls if needed.
pub fn estimated_menu_size(audio_mode: bool, has_skip_prompt: bool) -> Size<Pixels> {
    // Audio-only playback hides video/subtitle/capture actions and adds
    // Load Lyrics + Edit Tags, leaving fewer rows than the video menu.
    let rows: f32 = if audio_mode { 24.0 } else { 30.0 } + if has_skip_prompt { 1.0 } else { 0.0 };
    let headers: f32 = 5.0;
    let separators: f32 = 4.0;
    let height = CONTEXT_MENU_PADDING * 2.0
        + rows * CONTEXT_MENU_ROW_HEIGHT
        + headers * CONTEXT_MENU_HEADER_HEIGHT
        + separators * CONTEXT_MENU_SEPARATOR_HEIGHT;
    size(px(CONTEXT_MENU_WIDTH), px(height))
}

fn shortcut_hint(view: &PlayerView, action: &str) -> String {
    crate::keymap::display_chord_for(view.controller.config(), action).unwrap_or_default()
}

fn context_header(title: &str) -> AnyElement {
    div()
        .h(px(CONTEXT_MENU_HEADER_HEIGHT))
        .flex()
        .items_center()
        .px(px(14.))
        .pt(px(2.))
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(TEXT_MUTED)
        .child(title.to_uppercase())
        .into_any_element()
}

fn context_separator() -> AnyElement {
    div()
        .h(px(CONTEXT_MENU_SEPARATOR_HEIGHT))
        .flex()
        .items_center()
        .px(px(8.))
        .child(div().w_full().h(px(1.)).bg(hsla(0.0, 0.0, 1.0, 0.10)))
        .into_any_element()
}

fn context_item_state(
    id: &'static str,
    label: impl Into<String>,
    hint: String,
    active: bool,
    cx: &mut Context<PlayerView>,
    handler: impl Fn(&mut PlayerView, &mut Window, &mut Context<PlayerView>) + 'static,
) -> AnyElement {
    let label = label.into();
    let mut row = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .mx(px(4.))
        .px(px(8.))
        .h(px(CONTEXT_MENU_ROW_HEIGHT - 1.0))
        .rounded_md()
        .cursor_pointer()
        .text_size(px(12.5))
        .text_color(TEXT)
        .when(active, |el| el.bg(hsla(0.0, 0.0, 1.0, 0.10)))
        .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.12)))
        .child(
            div()
                .w(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .when(active, |el| el.child(IconName::Check)),
        )
        .child(div().flex_1().min_w(px(0.)).truncate().child(label));
    if !hint.is_empty() {
        row = row.child(
            div()
                .flex_shrink_0()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(hint),
        );
    }
    row.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
        cx.stop_propagation();
        this.context_menu = None;
        handler(this, window, cx);
    }))
    .into_any_element()
}

fn context_item(
    id: &'static str,
    label: impl Into<String>,
    hint: String,
    cx: &mut Context<PlayerView>,
    handler: impl Fn(&mut PlayerView, &mut Window, &mut Context<PlayerView>) + 'static,
) -> AnyElement {
    context_item_state(id, label, hint, false, cx, handler)
}

/// Render the active stage context menu overlay (backdrop + panel).
pub(crate) fn render_context_menu(
    view: &PlayerView,
    menu: &ContextMenuState,
    viewport: Size<Pixels>,
    fullscreen: bool,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let snapshot = view.controller.snapshot();
    let audio_mode = snapshot
        .metadata
        .as_ref()
        .is_some_and(|meta| !meta.has_video);
    let playing = matches!(
        snapshot.status,
        PlaybackStatus::Playing | PlaybackStatus::Loading
    );
    let palette = theme::palette(cx, &view.controller.config().appearance);
    let locale = view.locale;
    let t = |key: Key| i18n::translate(locale, key);
    let supports = |feature: BackendFeature| {
        capabilities::supports_feature_with_parity(&snapshot.capabilities, None, feature)
    };

    let mut rows: Vec<AnyElement> = Vec::new();

    rows.push(context_header(t(Key::CtxTransport)));
    rows.push(context_item(
        "ctx-play-pause",
        if playing { t(Key::Pause) } else { t(Key::Play) },
        shortcut_hint(view, "play_pause"),
        cx,
        |this, _window, cx| {
            let events = this.controller.toggle_pause();
            this.apply_and_show(events, cx);
        },
    ));
    rows.push(context_item(
        "ctx-previous",
        t(Key::CtxPreviousItem),
        shortcut_hint(view, "previous"),
        cx,
        |this, _window, cx| {
            let events = this.controller.previous_track();
            this.apply_and_show(events, cx);
        },
    ));
    rows.push(context_item(
        "ctx-next",
        t(Key::CtxNextItem),
        shortcut_hint(view, "next"),
        cx,
        |this, _window, cx| {
            let events = this.controller.next_track();
            this.apply_and_show(events, cx);
        },
    ));
    rows.push(context_item(
        "ctx-toggle-favorite",
        if snapshot.is_favorite {
            t(Key::RemoveFromFavorites)
        } else {
            t(Key::AddToFavorites)
        },
        shortcut_hint(view, "toggle_favorite"),
        cx,
        |this, _window, cx| {
            let events = this.controller.toggle_current_favorite();
            this.apply_and_show(events, cx);
        },
    ));
    if supports(BackendFeature::Chapters)
        && let Some(prompt) = snapshot.active_skip_prompt.as_ref()
    {
        let kind_label = i18n::skip_chapter_kind_label(locale, prompt.kind);
        rows.push(context_item(
            "ctx-skip-chapter",
            format!("{}: {}", t(Key::CtxSkipChapter), kind_label),
            shortcut_hint(view, "skip_chapter"),
            cx,
            |this, _window, cx| {
                let events = this.controller.skip_active_chapter();
                this.apply_and_show(events, cx);
            },
        ));
    }
    rows.push(context_separator());

    rows.push(context_header(t(Key::CtxOpen)));
    rows.push(context_item(
        "ctx-global-search",
        t(Key::CtxGlobalSearch),
        shortcut_hint(view, "global_search"),
        cx,
        |this, window, cx| this.open_global_search_modal(window, cx),
    ));
    rows.push(context_item(
        "ctx-open-file",
        t(Key::CtxOpenFile),
        shortcut_hint(view, "open_file"),
        cx,
        |this, _window, cx| this.open_file_dialog(cx),
    ));
    // --- Profiles & Workflow ---
    rows.push(context_item(
        "ctx-command-palette",
        t(Key::CtxCommandPalette),
        shortcut_hint(view, "open_command_palette"),
        cx,
        |this, window, cx| this.open_command_palette_modal(window, cx),
    ));
    rows.push(context_item(
        "ctx-open-folder",
        t(Key::CtxOpenFolder),
        String::new(),
        cx,
        |this, _window, cx| this.open_folder_dialog(cx),
    ));
    rows.push(context_item(
        "ctx-open-url",
        t(Key::CtxOpenUrl),
        shortcut_hint(view, "open_url"),
        cx,
        |this, window, cx| this.open_url_modal(window, cx),
    ));
    if audio_mode {
        rows.push(context_item(
            "ctx-load-lyrics",
            t(Key::CtxLoadLyrics),
            String::new(),
            cx,
            |this, _window, cx| this.load_lyrics_dialog(cx),
        ));
        // --- Audio Visuals, Tags & Groups ---
        if let Some(path) = snapshot
            .source
            .as_ref()
            .and_then(|source| source.local_path())
            .map(|path| path.to_path_buf())
        {
            rows.push(context_item(
                "ctx-edit-tags",
                t(Key::CtxEditTags),
                String::new(),
                cx,
                move |this, window, cx| {
                    this.open_edit_tags_modal(path.clone(), None, window, cx);
                },
            ));
        }
    }
    rows.push(context_separator());

    rows.push(context_header(t(Key::CtxMarkersCapture)));
    rows.push(context_item(
        "ctx-add-bookmark",
        t(Key::CtxAddBookmark),
        shortcut_hint(view, "add_bookmark"),
        cx,
        |this, _window, cx| {
            let events = this.controller.add_bookmark(None);
            this.apply_and_show(events, cx);
        },
    ));
    rows.push(context_item(
        "ctx-bookmarks",
        t(Key::CtxBookmarks),
        shortcut_hint(view, "toggle_bookmarks"),
        cx,
        |this, _window, cx| this.toggle_menu(MenuKind::Bookmarks, cx),
    ));
    if !audio_mode && supports(BackendFeature::Screenshot) {
        rows.push(context_item(
            "ctx-screenshot",
            t(Key::CtxScreenshotSubs),
            shortcut_hint(view, "screenshot"),
            cx,
            |this, _window, cx| {
                let events = this.controller.take_screenshot(ScreenshotMode::Subtitles);
                this.apply_and_show(events, cx);
            },
        ));
        rows.push(context_item(
            "ctx-screenshot-video",
            t(Key::CtxScreenshotVideo),
            shortcut_hint(view, "screenshot_video"),
            cx,
            |this, _window, cx| {
                let events = this.controller.take_screenshot(ScreenshotMode::Video);
                this.apply_and_show(events, cx);
            },
        ));
    }
    if !audio_mode && capabilities::external_ffmpeg_available() {
        // --- Video Crop, Export & Danmaku ---
        rows.push(context_item(
            "ctx-export-clip",
            t(Key::CtxExportClip),
            String::new(),
            cx,
            |this, window, cx| this.open_export_clip_modal(window, cx),
        ));
        rows.push(context_item(
            "ctx-contact-sheet",
            t(Key::CtxGenerateContactSheet),
            String::new(),
            cx,
            |this, _window, cx| this.generate_contact_sheet(cx),
        ));
    }
    rows.push(context_separator());

    rows.push(context_header(t(Key::CtxMenus)));
    if !audio_mode && supports(BackendFeature::SubtitleVisibility) {
        rows.push(context_item(
            "ctx-toggle-subtitles",
            t(Key::CtxToggleSubtitles),
            shortcut_hint(view, "toggle_sub_visibility"),
            cx,
            |this, _window, cx| {
                let events = this.controller.toggle_subtitle_visibility();
                this.apply_and_show(events, cx);
            },
        ));
    }
    if !audio_mode {
        rows.push(context_item(
            "ctx-toggle-danmaku",
            t(Key::CtxToggleDanmaku),
            shortcut_hint(view, "toggle_danmaku"),
            cx,
            |this, _window, cx| this.action_toggle_danmaku(cx),
        ));
    }
    let mut menu_links = vec![
        ("ctx-menu-speed", t(Key::CtxSpeed), MenuKind::Speed),
        ("ctx-menu-audio", t(Key::CtxAudio), MenuKind::Audio),
    ];
    if !audio_mode {
        menu_links.extend([
            ("ctx-menu-video", t(Key::CtxVideo), MenuKind::Video),
            (
                "ctx-menu-subtitles",
                t(Key::CtxSubtitles),
                MenuKind::Subtitles,
            ),
        ]);
    }
    if supports(BackendFeature::Chapters) {
        menu_links.push(("ctx-menu-chapters", t(Key::CtxChapters), MenuKind::Chapters));
    }
    for (id, label, kind) in menu_links {
        rows.push(context_item(
            id,
            label,
            String::new(),
            cx,
            move |this, _window, cx| this.open_hud_menu(kind, cx),
        ));
    }
    rows.push(context_item(
        "ctx-menu-sleep-timer",
        t(Key::CtxSleepTimer),
        shortcut_hint(view, "toggle_sleep_timer"),
        cx,
        |this, _window, cx| this.open_hud_menu(MenuKind::SleepTimer, cx),
    ));
    rows.push(context_separator());

    rows.push(context_header(t(Key::CtxWindowApp)));
    rows.push(context_item(
        "ctx-mini-player",
        if view.mini_mode {
            t(Key::CtxExitMiniPlayer)
        } else {
            t(Key::CtxMiniPlayer)
        },
        shortcut_hint(view, "toggle_mini_player"),
        cx,
        |this, window, cx| this.toggle_mini_player(window, cx),
    ));
    rows.push(context_item_state(
        "ctx-always-on-top",
        t(Key::CtxAlwaysOnTop),
        shortcut_hint(view, "toggle_always_on_top"),
        view.always_on_top,
        cx,
        |this, window, cx| this.toggle_always_on_top(window, cx),
    ));
    rows.push(context_item_state(
        "ctx-fullscreen",
        t(Key::CtxFullscreen),
        shortcut_hint(view, "fullscreen"),
        fullscreen,
        cx,
        |this, window, cx| {
            this.action_toggle_fullscreen(window, cx);
        },
    ));
    rows.push(context_item(
        "ctx-media-info",
        t(Key::CtxMediaInfo),
        shortcut_hint(view, "open_media_info"),
        cx,
        |this, window, cx| this.open_media_info_modal(window, cx),
    ));
    rows.push(context_item(
        "ctx-sidebar",
        t(Key::CtxPlaylistSidebar),
        shortcut_hint(view, "toggle_sidebar"),
        cx,
        |this, window, cx| this.toggle_sidebar(window, cx),
    ));
    rows.push(context_item(
        "ctx-settings",
        t(Key::CtxSettings),
        shortcut_hint(view, "open_settings"),
        cx,
        |this, window, cx| this.open_settings_modal(window, cx),
    ));

    let max_height = (viewport.height.as_f32() - CONTEXT_MENU_MARGIN * 2.0).max(200.0);
    let panel = div()
        .id("stage-context-menu")
        .absolute()
        .left(menu.position.x)
        .top(menu.position.y)
        .w(px(CONTEXT_MENU_WIDTH))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .py(px(5.))
        .rounded_xl()
        .bg(palette.menu_bg)
        .border_1()
        .border_color(palette.accent_border)
        .shadow_2xl()
        .occlude()
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.stop_propagation()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()),
        )
        .child(
            div()
                .id("stage-context-menu-scroll")
                .flex_1()
                .min_h(px(0.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows),
        );

    let backdrop = div()
        .id("stage-context-menu-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.context_menu = None;
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.context_menu = None;
                cx.notify();
            }),
        );

    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .child(backdrop)
        .child(panel)
        .into_any_element()
}

impl PlayerView {
    pub(crate) fn open_context_menu(
        &mut self,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (audio_mode, has_skip_prompt) = {
            let snapshot = self.controller.snapshot();
            (
                snapshot
                    .metadata
                    .as_ref()
                    .is_some_and(|meta| !meta.has_video),
                snapshot.active_skip_prompt.is_some(),
            )
        };
        let menu_size = estimated_menu_size(audio_mode, has_skip_prompt);
        let position = clamp_menu_position(anchor, menu_size, window.viewport_size());
        self.open_menu = None;
        self.context_menu = Some(ContextMenuState { position });
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_position_clamps_to_inside_viewport_edges() {
        let menu = size(px(240.), px(500.));
        let viewport = size(px(1000.), px(700.));
        // Interior anchors stay put.
        assert_eq!(
            clamp_menu_position(point(px(120.), px(80.)), menu, viewport),
            point(px(120.), px(80.))
        );
        // Bottom-right anchors shift fully inside the margin.
        let clamped = clamp_menu_position(point(px(950.), px(690.)), menu, viewport);
        assert_eq!(clamped, point(px(752.), px(192.)));
        // Negative / zero anchors clamp to the margin.
        let clamped = clamp_menu_position(point(px(-40.), px(-10.)), menu, viewport);
        assert_eq!(clamped, point(px(8.), px(8.)));
    }

    #[test]
    fn menu_position_handles_viewport_smaller_than_menu() {
        let menu = size(px(240.), px(700.));
        let viewport = size(px(200.), px(400.));
        let clamped = clamp_menu_position(point(px(150.), px(350.)), menu, viewport);
        assert_eq!(clamped, point(px(8.), px(8.)));
    }

    #[test]
    fn estimated_menu_size_hides_video_only_rows_for_audio() {
        let video = estimated_menu_size(false, false);
        let video_skip = estimated_menu_size(false, true);
        let audio = estimated_menu_size(true, false);
        let audio_skip = estimated_menu_size(true, true);
        assert_eq!(video.width, px(CONTEXT_MENU_WIDTH));
        assert!(audio.height < video.height);
        assert!(video.height > px(600.));
        let expected_video_height = CONTEXT_MENU_PADDING * 2.0
            + 30.0 * CONTEXT_MENU_ROW_HEIGHT
            + 5.0 * CONTEXT_MENU_HEADER_HEIGHT
            + 4.0 * CONTEXT_MENU_SEPARATOR_HEIGHT;
        let expected_audio_height = CONTEXT_MENU_PADDING * 2.0
            + 24.0 * CONTEXT_MENU_ROW_HEIGHT
            + 5.0 * CONTEXT_MENU_HEADER_HEIGHT
            + 4.0 * CONTEXT_MENU_SEPARATOR_HEIGHT;
        assert_eq!(video.height, px(expected_video_height));
        assert_eq!(audio.height, px(expected_audio_height));
        assert_eq!(
            video_skip.height,
            px(expected_video_height + CONTEXT_MENU_ROW_HEIGHT)
        );
        assert_eq!(
            audio_skip.height,
            px(expected_audio_height + CONTEXT_MENU_ROW_HEIGHT)
        );
    }

    #[test]
    fn menu_size_with_skip_prompt_keeps_last_row_above_bottom_edge() {
        let viewport = size(px(1000.), px(1200.));
        let menu = estimated_menu_size(false, true);
        let clamped = clamp_menu_position(point(px(950.), px(1150.)), menu, viewport);
        assert_eq!(
            clamped.y.as_f32() + menu.height.as_f32(),
            viewport.height.as_f32() - CONTEXT_MENU_MARGIN
        );
    }

    #[test]
    fn shortcut_hints_format_modifiers_and_keys() {
        use crate::keymap::display_chord;
        assert_eq!(display_chord("ctrl-d"), "Ctrl+D");
        assert_eq!(display_chord("shift-v"), "Shift+V");
        assert_eq!(display_chord("space"), "Space");
        assert_eq!(display_chord("ctrl-,"), "Ctrl+,");
        assert_eq!(display_chord("pageup"), "PageUp");
    }
}
