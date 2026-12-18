//! Searchable subtitle transcript sidebar panel.
//!
//! Shows the cues of the loaded external subtitle with live text search,
//! auto-scroll to the active cue, click-to-seek, per-line clipboard copy and
//! one-click copy of all matching cues.

use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, Hsla, IntoElement, ListSizingBehavior,
    ParentElement, StatefulInteractiveElement, Styled, div, hsla, px, uniform_list,
};
use gpui_component::ActiveTheme as _;
use gpui_component::Sizable;
use gpui_component::input::Input;
use gpui_kit_assets::IconName;
use lumina_core::{SubtitleDocument, format_duration};

use crate::capabilities;
use crate::i18n::{self, Key};
use crate::player::{
    EmbeddedTranscriptViewState, PlayerView, current_embedded_transcript_target,
    embedded_transcript_view_state,
};
use crate::theme;

/// Fixed row height for the virtualized transcript list. Long cue text is
/// clamped to two lines while the full cue remains available for copying.
pub(crate) const TRANSCRIPT_ROW_HEIGHT: f32 = 44.0;

/// One row materialized from a filtered transcript position. `cue_index`
/// always refers to the source document cue so active highlighting, IDs,
/// seeking and copying stay stable when a search filter is applied.
#[derive(Debug, Clone, PartialEq)]
struct TranscriptRow {
    cue_index: usize,
    timestamp: String,
    text: String,
    seek_target_secs: f64,
    is_active: bool,
}

/// Shared filtered-match cache for the Transcript tab. Pump auto-scroll and
/// panel rendering reuse the same sorted cue-index list until the document
/// revision or filter text changes. `matching: None` means the unfiltered
/// transcript, where list positions map 1:1 to source cue indices.
#[derive(Debug, Default)]
pub(crate) struct TranscriptSearchCache {
    document_revision: Option<u64>,
    query: String,
    matching: Option<Rc<Vec<usize>>>,
}

impl TranscriptSearchCache {
    pub(crate) fn invalidate(&mut self) {
        self.document_revision = None;
        self.query.clear();
        self.matching = None;
    }

    pub(crate) fn matching_for(
        &mut self,
        document: &SubtitleDocument,
        document_revision: u64,
        query: &str,
    ) -> Option<Rc<Vec<usize>>> {
        let query = query.trim();
        if self.document_revision != Some(document_revision) || self.query != query {
            self.document_revision = Some(document_revision);
            self.query.clear();
            self.query.push_str(query);
            self.matching = if query.is_empty() {
                None
            } else {
                Some(Rc::new(transcript_matching_indices(document, query)))
            };
        }
        self.matching.clone()
    }

    pub(crate) fn active_row_index(
        &mut self,
        document: &SubtitleDocument,
        document_revision: u64,
        query: &str,
        position_secs: f64,
    ) -> Option<usize> {
        let active = document.active_cue_index(position_secs);
        if query.trim().is_empty() {
            // Unfiltered rows map directly to source cue indices; refresh the
            // cache key and drop any previous filter allocation without
            // building an index list.
            let _ = self.matching_for(document, document_revision, query);
            return active;
        }
        let matching = self.matching_for(document, document_revision, query)?;
        let active = active?;
        // Search results are source-ordered, so map the active cue with a
        // binary search instead of scanning the filtered list.
        matching.binary_search(&active).ok()
    }
}

fn transcript_matching_indices(document: &SubtitleDocument, query: &str) -> Vec<usize> {
    document.search(query.trim())
}

fn transcript_row(
    document: &SubtitleDocument,
    matching: Option<&[usize]>,
    list_index: usize,
    active_cue: Option<usize>,
    subtitle_delay: f64,
) -> Option<TranscriptRow> {
    let cue_index = match matching {
        Some(indices) => *indices.get(list_index)?,
        None => list_index,
    };
    let cue = document.cues.get(cue_index)?;
    Some(TranscriptRow {
        cue_index,
        timestamp: format_duration(cue.start_secs),
        text: cue.text.clone(),
        seek_target_secs: (cue.start_secs + subtitle_delay).max(0.0),
        is_active: active_cue == Some(cue_index),
    })
}

fn transcript_rows_in_range(
    document: &SubtitleDocument,
    matching: Option<&[usize]>,
    range: Range<usize>,
    active_cue: Option<usize>,
    subtitle_delay: f64,
) -> Vec<TranscriptRow> {
    range
        .filter_map(|list_index| {
            transcript_row(document, matching, list_index, active_cue, subtitle_delay)
        })
        .collect()
}

fn transcript_copy_all_text_from_matching(
    document: &SubtitleDocument,
    matching: Option<&[usize]>,
) -> Option<(String, usize)> {
    let texts = match matching {
        Some(indices) => indices
            .iter()
            .filter_map(|index| document.cues.get(*index))
            .map(|cue| cue.text.as_str())
            .collect::<Vec<_>>(),
        None => document
            .cues
            .iter()
            .map(|cue| cue.text.as_str())
            .collect::<Vec<_>>(),
    };
    if texts.is_empty() {
        return None;
    }
    Some((texts.join("\n"), texts.len()))
}

/// Build the clipboard payload for every cue matching `query`, in subtitle
/// order. Cues are separated by a newline while newlines inside a cue are
/// preserved. Returns `None` when nothing matches so callers can leave the
/// clipboard untouched.
#[cfg(test)]
fn transcript_copy_all_text(document: &SubtitleDocument, query: &str) -> Option<(String, usize)> {
    let query = query.trim();
    if query.is_empty() {
        transcript_copy_all_text_from_matching(document, None)
    } else {
        let matching = transcript_matching_indices(document, query);
        transcript_copy_all_text_from_matching(document, Some(&matching))
    }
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
    let surface_hover = theme_palette.surface_hover;

    let query = view.transcript_filter.read(cx).value().trim().to_string();
    let filter = div().px(px(12.)).pb(px(8.)).child(
        Input::new(&view.transcript_filter)
            .small()
            .w_full()
            .cleanable(true),
    );

    let Some(document) = view.controller.subtitle_document() else {
        view.transcript_search_cache.borrow_mut().invalidate();
        let embedded_target = current_embedded_transcript_target(&view.controller);
        let embedded = embedded_target.as_ref().map(|target| {
            let key_matches = view.embedded_transcript_key.as_ref() == Some(&target.key);
            embedded_transcript_view_state(target, key_matches, &view.embedded_transcript_status)
        });
        if let Some(ref state) = embedded {
            let (title, hint, action) = match state {
                EmbeddedTranscriptViewState::Unsupported => (
                    i18n::translate(locale, Key::TranscriptEmbeddedUnsupported).to_string(),
                    String::new(),
                    None,
                ),
                EmbeddedTranscriptViewState::Extracting => (
                    i18n::translate(locale, Key::TranscriptExtracting).to_string(),
                    String::new(),
                    None,
                ),
                EmbeddedTranscriptViewState::FfmpegMissing => {
                    if capabilities::external_ffmpeg_available() {
                        (
                            i18n::translate(locale, Key::TranscriptFfmpegMissing).to_string(),
                            i18n::translate(locale, Key::TranscriptFfmpegMissingHint).to_string(),
                            Some((
                                "transcript-retry-extract",
                                i18n::translate(locale, Key::TranscriptRetryExtract),
                            )),
                        )
                    } else {
                        (
                            i18n::translate(locale, Key::TranscriptFfmpegMissing).to_string(),
                            i18n::translate(locale, Key::CapabilityExternalFfmpegUnavailable)
                                .to_string(),
                            None,
                        )
                    }
                }
                EmbeddedTranscriptViewState::Failed(message) => (
                    locale.fmt(Key::TranscriptExtractFailed, &[message]),
                    i18n::translate(locale, Key::TranscriptExtractFailedHint).to_string(),
                    Some((
                        "transcript-retry-extract",
                        i18n::translate(locale, Key::TranscriptRetryExtract),
                    )),
                ),
                EmbeddedTranscriptViewState::ReadyToExtract => (
                    i18n::translate(locale, Key::TranscriptEmbeddedTrack).to_string(),
                    i18n::translate(locale, Key::TranscriptEmbeddedTrackHint).to_string(),
                    Some((
                        "transcript-extract-embedded",
                        i18n::translate(locale, Key::TranscriptExtractEmbedded),
                    )),
                ),
            };
            let action_element = action.map(|(id, label)| {
                div()
                    .id(id)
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
                    .child(label.to_string())
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.retry_embedded_transcript_extraction(cx);
                    }))
                    .into_any_element()
            });
            let body = if matches!(state, EmbeddedTranscriptViewState::Extracting) {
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
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg)
                            .child(IconName::LoaderCircle)
                            .child(title),
                    )
                    .children(action_element)
                    .into_any_element()
            } else {
                transcript_empty(&title, &hint, fg, muted, action_element)
            };
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .child(filter)
                .child(body)
                .into_any_element();
        }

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
            .hover(move |style| style.bg(surface_hover))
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

    let document_revision = view.controller.subtitle_document_revision();
    let matching =
        view.transcript_search_cache
            .borrow_mut()
            .matching_for(document, document_revision, &query);
    let matching_count = matching
        .as_ref()
        .map_or(document.cues.len(), |indices| indices.len());
    let copy_all_bar = (matching_count > 0).then(|| {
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
                    .hover(move |style| style.bg(surface_hover))
                    .child(i18n::translate(locale, Key::TranscriptCopyAll))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        let query = this.transcript_filter.read(cx).value().trim().to_string();
                        let document_revision = this.controller.subtitle_document_revision();
                        let copy_payload = {
                            let Some(document) = this.controller.subtitle_document() else {
                                this.transcript_search_cache.borrow_mut().invalidate();
                                return;
                            };
                            let matching = this.transcript_search_cache.borrow_mut().matching_for(
                                document,
                                document_revision,
                                &query,
                            );
                            transcript_copy_all_text_from_matching(
                                document,
                                matching.as_ref().map(|indices| indices.as_slice()),
                            )
                        };
                        let Some((copy_text, count)) = copy_payload else {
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
    let content: AnyElement = if document.is_empty() {
        transcript_empty(
            i18n::translate(locale, Key::TranscriptEmpty),
            i18n::translate(locale, Key::TranscriptEmptyHint),
            fg,
            muted,
            None,
        )
    } else if matching_count == 0 {
        transcript_empty(
            i18n::translate(locale, Key::TranscriptNoMatches),
            i18n::translate(locale, Key::TranscriptNoMatchesHint),
            fg,
            muted,
            None,
        )
    } else {
        let render_matching = matching.clone();
        let render = cx.processor(move |this, visible_range: Range<usize>, _window, cx| {
            let active_cue = this.controller.active_subtitle_cue_index();
            let delay = this.controller.snapshot().subtitle_delay;
            let rows = {
                let Some(document) = this.controller.subtitle_document() else {
                    this.transcript_search_cache.borrow_mut().invalidate();
                    return Vec::new();
                };
                transcript_rows_in_range(
                    document,
                    render_matching.as_ref().map(|indices| indices.as_slice()),
                    visible_range,
                    active_cue,
                    delay,
                )
            };
            rows.into_iter()
                .map(|row| {
                    let TranscriptRow {
                        cue_index,
                        timestamp,
                        text,
                        seek_target_secs,
                        is_active,
                    } = row;
                    let copy_text = text.clone();
                    let row_bg = if is_active {
                        accent_soft
                    } else {
                        hsla(0.0, 0.0, 0.0, 0.0)
                    };
                    div()
                        .id(("transcript-cue", cue_index))
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(7.))
                        .w_full()
                        .h(px(TRANSCRIPT_ROW_HEIGHT))
                        .overflow_hidden()
                        .px(px(8.))
                        .py(px(6.))
                        .rounded_md()
                        .bg(row_bg)
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let events = this.controller.seek_absolute(seek_target_secs);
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
                                .line_clamp(2)
                                .text_color(if is_active { accent } else { fg })
                                .child(text),
                        )
                        .child(
                            div()
                                .id(("transcript-copy", cue_index))
                                .flex_shrink_0()
                                .px(px(5.))
                                .py(px(2.))
                                .rounded_md()
                                .border_1()
                                .border_color(border)
                                .text_size(px(9.5))
                                .text_color(muted)
                                .cursor_pointer()
                                .hover(move |style| style.bg(surface_hover))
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
                        .into_any_element()
                })
                .collect::<Vec<_>>()
        });
        let list = uniform_list("transcript-cue-list", matching_count, render)
            .flex_grow_1()
            .size_full()
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .track_scroll(&view.transcript_scroll_handle);
        div()
            .id("transcript-scroll")
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .px(px(8.))
            .pb(px(10.))
            .child(list)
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

    fn large_document(count: usize) -> SubtitleDocument {
        SubtitleDocument {
            format: SubtitleFormat::Srt,
            cues: (0..count)
                .map(|index| SubtitleCue {
                    start_secs: index as f64,
                    end_secs: index as f64 + 1.0,
                    text: if index % 100 == 0 {
                        format!("marker cue {index}")
                    } else {
                        format!("plain cue {index}")
                    },
                })
                .collect(),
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
    fn large_filtered_rows_preserve_source_indices_and_active_mapping() {
        let document = large_document(2_500);
        let filtered = transcript_matching_indices(&document, "  marker ");
        assert_eq!(filtered.len(), 25);
        assert_eq!(filtered.first(), Some(&0));
        assert_eq!(filtered.last(), Some(&2_400));

        let row = transcript_row(&document, Some(&filtered), 15, Some(1_500), 0.25).unwrap();
        assert_eq!(row.cue_index, 1_500);
        assert_eq!(row.timestamp, format_duration(1_500.0));
        assert_eq!(row.text, "marker cue 1500");
        assert_eq!(row.seek_target_secs, 1_500.25);
        assert!(row.is_active);

        let detached_active =
            transcript_row(&document, Some(&filtered), 15, Some(1_501), 0.0).unwrap();
        assert!(!detached_active.is_active);

        let visible =
            transcript_rows_in_range(&document, Some(&filtered), 15..18, Some(1_600), 0.0);
        assert_eq!(
            visible
                .iter()
                .map(|row| (row.cue_index, row.is_active))
                .collect::<Vec<_>>(),
            vec![(1_500, false), (1_600, true), (1_700, false)]
        );

        let all = transcript_matching_indices(&document, "");
        assert_eq!(all.len(), 2_500);
        assert_eq!(
            transcript_row(&document, Some(&all), 2_499, None, 0.0)
                .unwrap()
                .cue_index,
            2_499
        );
        assert!(transcript_row(&document, Some(&all), 2_500, None, 0.0).is_none());
        assert_eq!(
            transcript_row(&document, Some(&all), 0, None, -2.0)
                .unwrap()
                .seek_target_secs,
            0.0
        );
        let unfiltered = transcript_rows_in_range(&document, None, 2_498..2_501, Some(2_499), 0.0);
        assert_eq!(
            unfiltered
                .iter()
                .map(|row| (row.cue_index, row.is_active))
                .collect::<Vec<_>>(),
            vec![(2_498, false), (2_499, true)]
        );

        let (copy_text, count) = transcript_copy_all_text(&document, "marker").unwrap();
        assert_eq!(count, 25);
        assert_eq!(copy_text.lines().count(), 25);
        assert!(copy_text.starts_with("marker cue 0\nmarker cue 100"));
    }

    #[test]
    fn transcript_search_cache_reuses_matches_and_invalidates_on_revision_filter_and_clear() {
        let document = large_document(2_500);
        let mut cache = TranscriptSearchCache::default();

        let first = cache.matching_for(&document, 1, "  marker ").unwrap();
        assert_eq!(first.len(), 25);
        assert_eq!(*first, transcript_matching_indices(&document, "marker"));

        let reused = cache.matching_for(&document, 1, "marker").unwrap();
        assert!(
            Rc::ptr_eq(&first, &reused),
            "unchanged revision and filter must reuse the cached matches"
        );

        // Pump active mapping and panel rendering share the same allocation.
        assert_eq!(
            cache.active_row_index(&document, 1, "marker", 1_500.5),
            Some(15)
        );
        let rendered = cache.matching_for(&document, 1, "marker").unwrap();
        assert!(Rc::ptr_eq(&first, &rendered));

        // Unfiltered mapping is direct and releases any filtered allocation.
        assert_eq!(
            cache.active_row_index(&document, 1, "", 1_500.5),
            Some(1_500)
        );
        assert!(cache.matching.is_none());
        assert!(cache.query.is_empty());
        let recomputed = cache.matching_for(&document, 1, "marker").unwrap();
        assert!(!Rc::ptr_eq(&first, &recomputed));

        // Filter changes replace the cached result.
        assert_eq!(
            cache.active_row_index(&document, 1, "marker cue 1500", 1_500.5),
            Some(0)
        );
        assert_eq!(
            cache.active_row_index(&document, 1, "marker", 50.5),
            None,
            "an active cue hidden by the filter has no transcript row"
        );
        let renamed = cache.matching_for(&document, 1, "marker cue 1500").unwrap();
        assert_eq!(*renamed, vec![1_500]);
        assert!(!Rc::ptr_eq(&recomputed, &renamed));

        // A document replacement with equal length but new revision invalidates
        // even when the query text is unchanged.
        let mut reloaded = large_document(2_500);
        reloaded.cues[1_500].text = "renamed cue 1500".into();
        assert_eq!(reloaded.cues.len(), document.cues.len());
        let replaced = cache.matching_for(&reloaded, 2, "marker").unwrap();
        assert_ne!(*replaced, *recomputed);
        assert_eq!(replaced.len(), 24);
        assert!(!replaced.contains(&1_500));
        assert_eq!(
            cache.active_row_index(&reloaded, 2, "renamed cue 1500", 1_500.5),
            Some(0)
        );

        // Clearing the document invalidates; reloading recomputes.
        cache.invalidate();
        assert!(cache.document_revision.is_none());
        assert!(cache.query.is_empty());
        assert!(cache.matching.is_none());
        let after_clear = cache.matching_for(&reloaded, 3, "marker").unwrap();
        assert_eq!(*after_clear, *replaced);
        assert!(!Rc::ptr_eq(&replaced, &after_clear));
    }

    #[test]
    fn transcript_search_cache_invalidates_same_size_embedded_documents_for_identical_query() {
        let content_a = "1\n00:00:01,000 --> 00:00:02,000\nAlpha\n";
        let content_b = "1\n00:00:01,000 --> 00:00:02,000\nBravo\n";
        assert_eq!(content_a.len(), content_b.len());
        let document_a = SubtitleDocument::parse(SubtitleFormat::Srt, content_a);
        let document_b = SubtitleDocument::parse(SubtitleFormat::Srt, content_b);

        let mut cache = TranscriptSearchCache::default();
        let matches_a = cache.matching_for(&document_a, 10, "Alpha").unwrap();
        assert_eq!(*matches_a, vec![0]);
        let reused = cache.matching_for(&document_a, 10, "Alpha").unwrap();
        assert!(Rc::ptr_eq(&matches_a, &reused));

        // Replacing the embedded document bumps the revision; the identical
        // query must recompute instead of reusing stale matches.
        let matches_b = cache.matching_for(&document_b, 11, "Alpha").unwrap();
        assert!(matches_b.is_empty());
        assert!(!Rc::ptr_eq(&matches_a, &matches_b));
        let reused_empty = cache.matching_for(&document_b, 11, "Alpha").unwrap();
        assert!(Rc::ptr_eq(&matches_b, &reused_empty));
    }

    #[test]
    fn empty_transcript_states_materialize_no_rows() {
        let empty = SubtitleDocument {
            format: SubtitleFormat::Srt,
            cues: Vec::new(),
        };
        let matching = transcript_matching_indices(&empty, "");
        assert!(matching.is_empty());
        assert!(transcript_rows_in_range(&empty, Some(&matching), 0..10, None, 0.0).is_empty());
        assert!(transcript_rows_in_range(&empty, None, 0..10, None, 0.0).is_empty());

        let document = large_document(200);
        let no_matches = transcript_matching_indices(&document, "not present");
        assert!(no_matches.is_empty());
        assert!(
            transcript_rows_in_range(&document, Some(&no_matches), 0..10, Some(0), 0.0).is_empty()
        );
        assert!(transcript_copy_all_text(&document, "not present").is_none());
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

    #[test]
    fn embedded_transcript_states_are_localized() {
        for key in [
            Key::TranscriptExtracting,
            Key::TranscriptExtractEmbedded,
            Key::TranscriptRetryExtract,
            Key::TranscriptEmbeddedUnsupported,
            Key::TranscriptFfmpegMissing,
            Key::TranscriptFfmpegMissingHint,
            Key::TranscriptExtractFailed,
            Key::TranscriptExtractFailedHint,
            Key::TranscriptEmbeddedTrack,
            Key::TranscriptEmbeddedTrackHint,
        ] {
            let en = i18n::translate(Locale::En, key);
            let zh = i18n::translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty(), "{key:?}");
            assert!(!zh.trim().is_empty(), "{key:?}");
            assert_ne!(en, zh, "{key:?}");
        }
        assert_eq!(
            Locale::ZhCn.fmt(Key::TranscriptExtractFailed, &["exit status 1"]),
            "内嵌字幕提取失败：exit status 1"
        );
    }
}
