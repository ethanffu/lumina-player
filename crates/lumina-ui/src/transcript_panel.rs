//! Searchable subtitle transcript sidebar panel.
//!
//! Shows the cues of the loaded external subtitle with live text search,
//! auto-scroll to the active cue, click-to-seek, per-line clipboard copy and
//! one-click copy of all matching cues.

use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, Hsla, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, hsla, px,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable;
use gpui_component::input::Input;
use lumina_core::{SubtitleDocument, format_duration};

use crate::i18n::{self, Key};
use crate::player::PlayerView;
use crate::theme;

/// Build the clipboard payload for every cue matching `query`, in subtitle
/// order. Cues are separated by a newline while newlines inside a cue are
/// preserved. Returns `None` when nothing matches so callers can leave the
/// clipboard untouched.
fn transcript_copy_all_text(document: &SubtitleDocument, query: &str) -> Option<(String, usize)> {
    let texts = document
        .search(query)
        .into_iter()
        .filter_map(|index| document.cues.get(index))
        .map(|cue| cue.text.as_str())
        .collect::<Vec<_>>();
    if texts.is_empty() {
        return None;
    }
    Some((texts.join("\n"), texts.len()))
}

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
    let copy_all_bar = (!matching.is_empty()).then(|| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .px(px(12.))
            .pb(px(8.))
            .child(
                div()
                    .id("transcript-copy-all")
                    .flex_shrink_0()
                    .px(px(7.))
                    .py(px(3.))
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .bg(accent_soft)
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(accent)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hsla(0.0, 0.0, 1.0, 0.12)))
                    .child(i18n::translate(locale, Key::TranscriptCopyAll))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        let query = this.transcript_filter.read(cx).value().trim().to_string();
                        let Some((copy_text, count)) = this
                            .controller
                            .subtitle_document()
                            .and_then(|document| transcript_copy_all_text(document, &query))
                        else {
                            return;
                        };
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_text));
                        let message = if count == 1 {
                            this.locale.fmt(Key::TranscriptCopiedOne, &[])
                        } else {
                            this.locale
                                .fmt(Key::TranscriptCopiedCount, &[&count.to_string()])
                        };
                        this.osd.show(message, Instant::now());
                        cx.notify();
                    })),
            )
            .into_any_element()
    });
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
        .children(copy_all_bar)
        .child(content)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;
    use lumina_core::{SubtitleCue, SubtitleFormat};

    fn sample_document() -> SubtitleDocument {
        SubtitleDocument {
            format: SubtitleFormat::Srt,
            cues: vec![
                SubtitleCue {
                    start_secs: 0.0,
                    end_secs: 1.0,
                    text: "First line".into(),
                },
                SubtitleCue {
                    start_secs: 1.0,
                    end_secs: 2.0,
                    text: "Second α\nsecond β".into(),
                },
                SubtitleCue {
                    start_secs: 2.0,
                    end_secs: 3.0,
                    text: "Third α".into(),
                },
            ],
        }
    }

    #[test]
    fn copy_all_filters_matching_cues_in_subtitle_order() {
        let document = sample_document();
        let (text, count) = transcript_copy_all_text(&document, "α").unwrap();
        assert_eq!(count, 2);
        assert_eq!(text, "Second α\nsecond β\nThird α");

        let (text, count) = transcript_copy_all_text(&document, "FIRST").unwrap();
        assert_eq!(count, 1);
        assert_eq!(text, "First line");
    }

    #[test]
    fn copy_all_empty_query_copies_all_and_no_matches_returns_none() {
        let document = sample_document();
        for query in ["", "   "] {
            let (text, count) = transcript_copy_all_text(&document, query).unwrap();
            assert_eq!(count, 3);
            assert_eq!(text, "First line\nSecond α\nsecond β\nThird α");
        }
        assert!(transcript_copy_all_text(&document, "missing").is_none());

        let empty = SubtitleDocument {
            format: SubtitleFormat::Srt,
            cues: Vec::new(),
        };
        assert!(transcript_copy_all_text(&empty, "").is_none());
    }

    #[test]
    fn copy_all_preserves_multiline_cues() {
        let document = sample_document();
        let (text, count) = transcript_copy_all_text(&document, "").unwrap();
        assert_eq!(count, 3);
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            vec!["First line", "Second α", "second β", "Third α"]
        );
        assert!(text.contains("Second α\nsecond β"));

        let (text, count) = transcript_copy_all_text(&document, "second").unwrap();
        assert_eq!(count, 1);
        assert_eq!(text, "Second α\nsecond β");
    }

    #[test]
    fn copy_all_labels_are_localized() {
        assert_eq!(
            i18n::translate(Locale::En, Key::TranscriptCopyAll),
            "Copy all"
        );
        assert_eq!(
            i18n::translate(Locale::ZhCn, Key::TranscriptCopyAll),
            "复制全部"
        );
        assert_eq!(
            Locale::En.fmt(Key::TranscriptCopiedOne, &[]),
            "Copied 1 subtitle line"
        );
        assert_eq!(
            Locale::ZhCn.fmt(Key::TranscriptCopiedOne, &[]),
            "已复制 1 条字幕"
        );
        assert_eq!(
            Locale::En.fmt(Key::TranscriptCopiedCount, &["3"]),
            "Copied 3 subtitle lines"
        );
        assert_eq!(
            Locale::ZhCn.fmt(Key::TranscriptCopiedCount, &["3"]),
            "已复制 3 条字幕"
        );
    }
}
