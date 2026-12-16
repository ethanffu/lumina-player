//! Searchable subtitle transcript sidebar panel.
//!
//! Shows the cues of the loaded external subtitle with live text search,
//! auto-scroll to the active cue, click-to-seek and per-line clipboard copy.

use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, Hsla, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, hsla, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable;
use gpui_component::input::Input;
use lumina_core::format_duration;

use crate::i18n::{self, Key};
use crate::player::PlayerView;
use crate::theme;

fn transcript_empty(
    title: &str,
    hint: &str,
    fg: Hsla,
    muted: Hsla,
    action: Option<AnyElement>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .px(px(18.))
        .py(px(32.))
        .text_center()
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(muted)
                .child(hint.to_string()),
        )
        .children(action)
        .into_any_element()
}

/// Render the Transcript sidebar tab.
pub(crate) fn render_transcript_tab(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let locale = view.locale;
    let theme_palette = theme::palette(cx, &view.controller.config().appearance);
    let (fg, muted, hover, border) = {
        let theme = cx.theme();
        (
            theme.colors.sidebar_foreground,
            theme.colors.muted_foreground,
            theme.colors.list_hover,
            theme.colors.sidebar_border,
        )
    };
    let accent = theme_palette.accent;
    let accent_soft = theme_palette.accent_soft_bg;

    let query = view.transcript_filter.read(cx).value().trim().to_string();
    let filter = div().px(px(12.)).pb(px(8.)).child(
        Input::new(&view.transcript_filter)
            .small()
            .w_full()
            .cleanable(true),
    );

    let Some(document) = view.controller.subtitle_document() else {
        let load_button = div()
            .id("transcript-load-subtitle")
            .mt(px(4.))
            .px(px(11.))
            .py(px(5.))
            .rounded_md()
            .bg(accent_soft)
            .border_1()
            .border_color(border)
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(accent)
            .cursor_pointer()
            .hover(move |style| style.bg(hsla(0.0, 0.0, 1.0, 0.12)))
            .child(i18n::translate(locale, Key::TranscriptLoadSubtitle))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.load_subtitle_dialog(cx);
            }));
        let body = transcript_empty(
            i18n::translate(locale, Key::TranscriptEmpty),
            i18n::translate(locale, Key::TranscriptEmptyHint),
            fg,
            muted,
            Some(load_button.into_any_element()),
        );
        return div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(filter)
            .child(body)
            .into_any_element();
    };

    let matching = document.search(&query);
    let active_cue = view.controller.active_subtitle_cue_index();
    let delay = view.controller.snapshot().subtitle_delay;
    let content: AnyElement = if document.is_empty() {
        transcript_empty(
            i18n::translate(locale, Key::TranscriptEmpty),
            i18n::translate(locale, Key::TranscriptEmptyHint),
            fg,
            muted,
            None,
        )
    } else if matching.is_empty() {
        transcript_empty(
            i18n::translate(locale, Key::TranscriptNoMatches),
            i18n::translate(locale, Key::TranscriptNoMatchesHint),
            fg,
            muted,
            None,
        )
    } else {
        let rows = matching
            .iter()
            .filter_map(|&index| {
                let cue = document.cues.get(index)?;
                let is_active = active_cue == Some(index);
                let timestamp = format_duration(cue.start_secs);
                let text = cue.text.clone();
                let copy_text = cue.text.clone();
                let seek_target = (cue.start_secs + delay).max(0.0);
                let row_bg = if is_active {
                    accent_soft
                } else {
                    hsla(0.0, 0.0, 0.0, 0.0)
                };
                Some(
                    div()
                        .id(("transcript-cue", index))
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(7.))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded_md()
                        .bg(row_bg)
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.seek_absolute(seek_target);
                            this.apply_and_show(events, cx);
                        }))
                        .child(
                            div()
                                .flex_shrink_0()
                                .pt(px(1.))
                                .text_size(px(10.))
                                .font_weight(if is_active {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_active { accent } else { muted })
                                .child(timestamp),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_size(px(11.5))
                                .line_height(px(16.))
                                .text_color(if is_active { accent } else { fg })
                                .child(text),
                        )
                        .child(
                            div()
                                .id(("transcript-copy", index))
                                .flex_shrink_0()
                                .px(px(5.))
                                .py(px(2.))
                                .rounded_md()
                                .border_1()
                                .border_color(border)
                                .text_size(px(9.5))
                                .text_color(muted)
                                .cursor_pointer()
                                .hover(move |style| style.bg(hsla(0.0, 0.0, 1.0, 0.12)))
                                .child(i18n::translate(locale, Key::TranscriptCopyLine))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_text.clone(),
                                    ));
                                    this.osd.show(
                                        i18n::translate(this.locale, Key::TranscriptCopied),
                                        Instant::now(),
                                    );
                                    cx.notify();
                                })),
                        )
                        .into_any_element(),
                )
            })
            .collect::<Vec<_>>();
        div()
            .id("transcript-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&view.transcript_scroll_handle)
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(8.))
            .pb(px(10.))
            .children(rows)
            .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(filter)
        .child(content)
        .into_any_element()
}
