use super::*;

use lumina_core::{
    OpenSubtitlesResult, SubtitleSearchClient, filename_search_query, subtitle_download_dir,
};

pub(crate) struct SubtitleSearchModal {
    pub generation: u64,
    pub query: Entity<InputState>,
    pub language: Entity<InputState>,
    pub results: Vec<OpenSubtitlesResult>,
    pub selected: usize,
    pub searching: bool,
    pub downloading: Option<i64>,
    pub has_searched: bool,
    pub error: Option<String>,
    pub scroll_handle: ScrollHandle,
    pub _subscriptions: Vec<Subscription>,
    pub _keystroke_subscription: Subscription,
}

fn select_previous_result(selected: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        selected.min(len - 1).saturating_sub(1)
    }
}

fn select_next_result(selected: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        selected.min(len - 1).saturating_add(1).min(len - 1)
    }
}

fn subtitle_source_matches(current: Option<&str>, expected: Option<&str>) -> bool {
    current == expected
}

pub(crate) fn render_subtitle_search(
    view: &PlayerView,
    modal: &SubtitleSearchModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let has_api_key = view
        .controller
        .config()
        .subtitles
        .opensubtitles_api_key
        .as_deref()
        .is_some_and(|key| !key.trim().is_empty());
    let selected = modal.selected.min(modal.results.len().saturating_sub(1));

    let inputs = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(18.))
        .pb(px(8.))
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
                        .child(Input::new(&modal.query).w_full().cleanable(true)),
                )
                .child(
                    div()
                        .w(px(170.))
                        .child(Input::new(&modal.language).w_full().cleanable(true)),
                )
                .child(
                    modal_button(
                        "subtitle-search-run",
                        if modal.searching {
                            i18n::translate(locale, Key::SubtitleSearchSearching)
                        } else {
                            i18n::translate(locale, Key::Search)
                        },
                        true,
                        palette,
                    )
                    .when(modal.searching, |el| el.opacity(0.6))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.submit_subtitle_search(window, cx);
                    })),
                ),
        )
        .when(!has_api_key, |el| {
            el.child(
                div()
                    .text_size(px(11.))
                    .text_color(hsla(0.11, 0.9, 0.62, 1.0))
                    .child(i18n::translate(locale, Key::SubtitleSearchNoApiKey)),
            )
        });

    let content: AnyElement = if modal.searching {
        div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .text_color(TEXT_MUTED)
            .child(i18n::translate(locale, Key::SubtitleSearchSearching))
            .into_any_element()
    } else if let Some(error) = modal.error.as_ref() {
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .p(px(20.))
            .text_center()
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(DANGER)
                    .child(error.clone()),
            )
            .into_any_element()
    } else if !modal.has_searched {
        div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .p(px(20.))
            .text_center()
            .text_size(px(12.))
            .text_color(TEXT_MUTED)
            .child(i18n::translate(locale, Key::SubtitleSearchReady))
            .into_any_element()
    } else if modal.results.is_empty() {
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .p(px(20.))
            .text_center()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT)
                    .child(i18n::translate(locale, Key::SubtitleSearchNoResults)),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(TEXT_MUTED)
                    .child(i18n::translate(locale, Key::SubtitleSearchNoResultsHint)),
            )
            .into_any_element()
    } else {
        let rows = modal
            .results
            .iter()
            .enumerate()
            .map(|(index, result)| {
                let is_selected = index == selected;
                let downloading = modal.downloading == Some(result.file_id);
                let rating = result
                    .rating
                    .map(|rating| format!("{rating:.1} ★"))
                    .unwrap_or_else(|| "—".to_string());
                div()
                    .id(("subtitle-search-row", index))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(7.))
                    .rounded_md()
                    .cursor_pointer()
                    .when(is_selected, |el| el.bg(palette.accent_soft_bg))
                    .hover(move |style| style.bg(hsla(0.0, 0.0, 1.0, 0.08)))
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            cx.stop_propagation();
                            let should_download =
                                if let Some(Modal::SubtitleSearch(modal)) = &mut this.modal {
                                    modal.selected = index;
                                    modal.scroll_handle.scroll_to_item(index);
                                    event.click_count() >= 2
                                        && !modal.searching
                                        && modal.downloading.is_none()
                                } else {
                                    false
                                };
                            if should_download {
                                this.download_selected_subtitle(window, cx);
                            }
                            cx.notify();
                        }),
                    )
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
                            .child(result.language.to_uppercase()),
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
                                    .child(result.file_name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(10.5))
                                    .text_color(TEXT_MUTED)
                                    .child(format!(
                                        "{} · {}",
                                        rating,
                                        locale.fmt(
                                            Key::SubtitleSearchDownloads,
                                            &[&result.download_count.to_string()]
                                        )
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id(("subtitle-search-download", index))
                            .flex_shrink_0()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded_md()
                            .text_size(px(11.))
                            .text_color(if downloading || is_selected {
                                palette.accent
                            } else {
                                TEXT_MUTED
                            })
                            .when(downloading, |el| el.opacity(0.6))
                            .when(!downloading, |el| {
                                el.cursor_pointer()
                                    .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.10)))
                            })
                            .child(if downloading {
                                i18n::translate(locale, Key::SubtitleSearchDownloading).to_string()
                            } else {
                                i18n::translate(locale, Key::SubtitleSearchDownload).to_string()
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                let should_download =
                                    if let Some(Modal::SubtitleSearch(modal)) = &mut this.modal {
                                        modal.selected = index;
                                        !modal.searching && modal.downloading.is_none()
                                    } else {
                                        false
                                    };
                                if should_download {
                                    this.download_selected_subtitle(window, cx);
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        div()
            .id("subtitle-search-results")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .track_scroll(&modal.scroll_handle)
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(14.))
            .children(rows)
            .into_any_element()
    };

    let body = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(inputs)
        .when(!modal.results.is_empty() && !modal.searching, |el| {
            el.child(
                div()
                    .px(px(18.))
                    .pb(px(4.))
                    .text_size(px(10.5))
                    .text_color(TEXT_MUTED)
                    .child(locale.fmt(
                        Key::SubtitleSearchResultsCount,
                        &[&modal.results.len().to_string()],
                    )),
            )
        })
        .child(content)
        .into_any_element();

    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(TEXT_MUTED)
                .child(i18n::translate(locale, Key::SubtitleSearchSelectHint)),
        )
        .child(div().ml_auto())
        .child(
            modal_button(
                "subtitle-search-close",
                i18n::translate(locale, Key::Close),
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
                "subtitle-search-download",
                i18n::translate(locale, Key::SubtitleSearchDownload),
                true,
                palette,
            )
            .when(
                modal.results.is_empty() || modal.downloading.is_some(),
                |el| el.opacity(0.5),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.download_selected_subtitle(window, cx);
            })),
        )
        .into_any_element();

    modal_shell(
        i18n::translate(locale, Key::SubtitleSearchTitle),
        Some(i18n::translate(locale, Key::SubtitleSearchSubtitle)),
        660.0,
        Some(540.0),
        body,
        footer,
        palette,
    )
}

impl PlayerView {
    pub(crate) fn open_subtitle_search_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        self.context_menu = None;
        let locale = self.locale;
        let snapshot = self.controller.snapshot();
        let initial_query = snapshot
            .source
            .as_ref()
            .and_then(|source| source.local_path())
            .map(filename_search_query)
            .filter(|query| !query.is_empty())
            .unwrap_or_else(|| snapshot.title.clone());
        let query_placeholder = i18n::translate(locale, Key::SubtitleSearchQueryPlaceholder);
        let query = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder(query_placeholder);
            if initial_query.is_empty() {
                state
            } else {
                state.default_value(initial_query)
            }
        });
        let language_placeholder = i18n::translate(locale, Key::SubtitleSearchLanguagePlaceholder);
        let language = cx.new(|cx| InputState::new(window, cx).placeholder(language_placeholder));
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &query,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.submit_subtitle_search(window, cx);
                }
                InputEvent::Change => {
                    if let Some(Modal::SubtitleSearch(modal)) = &mut this.modal {
                        modal.results.clear();
                        modal.selected = 0;
                        modal.has_searched = false;
                        modal.error = None;
                    }
                    cx.notify();
                }
                _ => {}
            },
        ));
        subscriptions.push(cx.subscribe(&language, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(Modal::SubtitleSearch(modal)) = &mut this.modal
            {
                modal.results.clear();
                modal.selected = 0;
                modal.has_searched = false;
                modal.error = None;
            }
            cx.notify();
        }));
        let weak = cx.weak_entity();
        let keystroke_subscription = cx.intercept_keystrokes(move |event, window, cx| {
            let key = event.keystroke.key.as_str();
            if !matches!(key, "up" | "down" | "enter" | "escape" | "esc") {
                return;
            }
            let handled = weak
                .update(cx, |this, cx| {
                    if !matches!(this.modal, Some(Modal::SubtitleSearch(_))) {
                        return false;
                    }
                    match key {
                        "escape" | "esc" => {
                            this.close_modal(window, cx);
                            true
                        }
                        "up" => {
                            if let Some(Modal::SubtitleSearch(modal)) = &mut this.modal {
                                modal.selected =
                                    select_previous_result(modal.selected, modal.results.len());
                                modal.scroll_handle.scroll_to_item(modal.selected);
                            }
                            cx.notify();
                            true
                        }
                        "down" => {
                            if let Some(Modal::SubtitleSearch(modal)) = &mut this.modal
                                && !modal.results.is_empty()
                            {
                                modal.selected =
                                    select_next_result(modal.selected, modal.results.len());
                                modal.scroll_handle.scroll_to_item(modal.selected);
                            }
                            cx.notify();
                            true
                        }
                        "enter" => {
                            let has_results = matches!(
                                &this.modal,
                                Some(Modal::SubtitleSearch(modal))
                                    if !modal.results.is_empty()
                                        && !modal.searching
                                        && modal.downloading.is_none()
                            );
                            if has_results {
                                this.download_selected_subtitle(window, cx);
                            } else {
                                this.submit_subtitle_search(window, cx);
                            }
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
        self.subtitle_search_generation = self.subtitle_search_generation.wrapping_add(1);
        let generation = self.subtitle_search_generation;
        self.modal = Some(Modal::SubtitleSearch(SubtitleSearchModal {
            generation,
            query: query.clone(),
            language,
            results: Vec::new(),
            selected: 0,
            searching: false,
            downloading: None,
            has_searched: false,
            error: None,
            scroll_handle: ScrollHandle::new(),
            _subscriptions: subscriptions,
            _keystroke_subscription: keystroke_subscription,
        }));
        query.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn submit_subtitle_search(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::SubtitleSearch(modal)) = self.modal.as_ref() else {
            return;
        };
        if modal.searching {
            return;
        }
        let modal_generation = modal.generation;
        let query = modal.query.read(cx).value().trim().to_string();
        let language = modal.language.read(cx).value().trim().to_string();
        let Some(api_key) = self
            .controller
            .config()
            .subtitles
            .opensubtitles_api_key
            .clone()
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
        else {
            if let Some(Modal::SubtitleSearch(modal)) = &mut self.modal {
                modal.error =
                    Some(i18n::translate(self.locale, Key::SubtitleSearchNoApiKey).to_string());
            }
            cx.notify();
            return;
        };
        let media_path = self
            .controller
            .snapshot()
            .source
            .as_ref()
            .and_then(|source| source.local_path().map(|path| path.to_path_buf()));
        if query.is_empty() && language.is_empty() && media_path.is_none() {
            return;
        }
        let expected_source = self
            .controller
            .snapshot()
            .source
            .as_ref()
            .map(MediaSource::storage_uri);
        self.subtitle_operation_token = self.subtitle_operation_token.wrapping_add(1);
        let request_token = self.subtitle_operation_token;
        if let Some(Modal::SubtitleSearch(modal)) = &mut self.modal {
            modal.searching = true;
            modal.error = None;
            modal.selected = 0;
        }
        cx.notify();
        let locale = self.locale;
        let languages = (!language.is_empty()).then_some(language);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let client = SubtitleSearchClient::new(api_key);
                    client.search_for_media(media_path.as_deref(), &query, languages)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let same_modal = matches!(
                    &this.modal,
                    Some(Modal::SubtitleSearch(modal)) if modal.generation == modal_generation
                );
                if !same_modal || this.subtitle_operation_token != request_token {
                    return;
                }
                let current_source = this
                    .controller
                    .snapshot()
                    .source
                    .as_ref()
                    .map(MediaSource::storage_uri);
                let same_source =
                    subtitle_source_matches(current_source.as_deref(), expected_source.as_deref());
                if let Some(Modal::SubtitleSearch(modal)) = &mut this.modal {
                    modal.searching = false;
                    if same_source {
                        modal.has_searched = true;
                        match result {
                            Ok(results) => {
                                modal.results = results;
                                modal.selected = 0;
                                modal.scroll_handle.scroll_to_item(0);
                                modal.error = None;
                            }
                            Err(err) => {
                                modal.error = Some(
                                    locale.fmt(Key::SubtitleSearchFailed, &[&err.to_string()]),
                                );
                            }
                        }
                    } else {
                        // The user switched media while the search was in
                        // flight; discard results tied to the previous item.
                        modal.results.clear();
                        modal.selected = 0;
                        modal.has_searched = false;
                        modal.error = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn download_selected_subtitle(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Modal::SubtitleSearch(modal)) = self.modal.as_ref() else {
            return;
        };
        if modal.downloading.is_some() || modal.results.is_empty() {
            return;
        }
        let modal_generation = modal.generation;
        let selected = modal.selected.min(modal.results.len() - 1);
        let Some(result) = modal.results.get(selected).cloned() else {
            return;
        };
        let Some(api_key) = self
            .controller
            .config()
            .subtitles
            .opensubtitles_api_key
            .clone()
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
        else {
            if let Some(Modal::SubtitleSearch(modal)) = &mut self.modal {
                modal.error =
                    Some(i18n::translate(self.locale, Key::SubtitleSearchNoApiKey).to_string());
            }
            cx.notify();
            return;
        };
        let media_path = self
            .controller
            .snapshot()
            .source
            .as_ref()
            .and_then(|source| source.local_path().map(|path| path.to_path_buf()));
        let destination_dir = subtitle_download_dir(media_path.as_deref());
        let expected_source = self
            .controller
            .snapshot()
            .source
            .as_ref()
            .map(MediaSource::storage_uri);
        self.subtitle_operation_token = self.subtitle_operation_token.wrapping_add(1);
        let request_token = self.subtitle_operation_token;
        if let Some(Modal::SubtitleSearch(modal)) = &mut self.modal {
            modal.downloading = Some(result.file_id);
            modal.error = None;
        }
        cx.notify();
        let locale = self.locale;
        cx.spawn_in(window, async move |this, cx| {
            let download_result = cx
                .background_executor()
                .spawn(async move {
                    let client = SubtitleSearchClient::new(api_key);
                    client.download_to(&result, &destination_dir)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                let same_modal = matches!(
                    &this.modal,
                    Some(Modal::SubtitleSearch(modal)) if modal.generation == modal_generation
                );
                let active_request = same_modal && this.subtitle_operation_token == request_token;
                let current_source = this
                    .controller
                    .snapshot()
                    .source
                    .as_ref()
                    .map(MediaSource::storage_uri);
                let same_source =
                    subtitle_source_matches(current_source.as_deref(), expected_source.as_deref());
                match download_result {
                    Ok(path) => {
                        if active_request {
                            if let Some(Modal::SubtitleSearch(modal)) = &mut this.modal {
                                modal.downloading = None;
                            }
                            if same_source {
                                this.close_modal(window, cx);
                            }
                        }
                        if same_source {
                            let events = this.controller.add_external_subtitle(path);
                            this.apply_and_show(events, cx);
                        } else {
                            // The video changed while downloading: keep the
                            // file but never attach it to the new item.
                            let message = locale.fmt(
                                Key::SubtitleSearchDownloaded,
                                &[&path.display().to_string()],
                            );
                            this.osd.show(message, Instant::now());
                            this.controls_visible = true;
                            this.last_mouse_activity = Instant::now();
                            cx.notify();
                        }
                    }
                    Err(err) => {
                        if active_request {
                            if let Some(Modal::SubtitleSearch(modal)) = &mut this.modal {
                                modal.downloading = None;
                                if same_source {
                                    modal.error = Some(locale.fmt(
                                        Key::SubtitleSearchDownloadFailed,
                                        &[&err.to_string()],
                                    ));
                                }
                            }
                            cx.notify();
                        }
                    }
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{select_next_result, select_previous_result, subtitle_source_matches};

    #[test]
    fn subtitle_request_is_only_current_for_same_source() {
        assert!(subtitle_source_matches(
            Some("file:///videos/a.mkv"),
            Some("file:///videos/a.mkv")
        ));
        assert!(!subtitle_source_matches(
            Some("file:///videos/b.mkv"),
            Some("file:///videos/a.mkv")
        ));
        assert!(!subtitle_source_matches(None, Some("file:///videos/a.mkv")));
        assert!(subtitle_source_matches(None, None));
    }

    #[test]
    fn subtitle_selection_stays_within_result_bounds() {
        assert_eq!(select_previous_result(0, 0), 0);
        assert_eq!(select_next_result(0, 0), 0);
        assert_eq!(select_previous_result(0, 3), 0);
        assert_eq!(select_previous_result(2, 3), 1);
        assert_eq!(select_previous_result(9, 3), 1);
        assert_eq!(select_next_result(2, 3), 2);
        assert_eq!(select_next_result(9, 3), 2);
        assert_eq!(select_next_result(0, 3), 1);
    }
}
