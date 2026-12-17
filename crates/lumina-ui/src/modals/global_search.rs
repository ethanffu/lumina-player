use super::*;

fn filtered_global_hits(
    hits: Vec<GlobalSearchHit>,
    filter: Option<GlobalSearchKind>,
) -> Vec<GlobalSearchHit> {
    match filter {
        None => hits,
        Some(kind) => hits.into_iter().filter(|hit| hit.kind == kind).collect(),
    }
}

impl GlobalSearchResults {
    pub(crate) fn filtered_hits(&self, filter: Option<GlobalSearchKind>) -> Vec<GlobalSearchHit> {
        filtered_global_hits(self.hits.clone(), filter)
    }
}

fn kind_key(kind: GlobalSearchKind) -> Key {
    match kind {
        GlobalSearchKind::Queue => Key::GlobalSearchQueue,
        GlobalSearchKind::Library => Key::GlobalSearchLibrary,
        GlobalSearchKind::Favorite => Key::GlobalSearchFavorites,
        GlobalSearchKind::History => Key::GlobalSearchHistory,
        GlobalSearchKind::SavedPlaylist => Key::GlobalSearchPlaylistKind,
    }
}

fn kind_label(locale: Locale, kind: GlobalSearchKind) -> &'static str {
    i18n::translate(locale, kind_key(kind))
}

fn media_kind_label(locale: Locale, kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => i18n::translate(locale, Key::Video),
        MediaKind::Audio => i18n::translate(locale, Key::Audio),
    }
}

fn raw_media_kind_token(value: &str) -> Option<MediaKind> {
    match value.trim() {
        "Video" => Some(MediaKind::Video),
        "Audio" => Some(MediaKind::Audio),
        _ => None,
    }
}

fn saved_playlist_item_count(subtitle: &str) -> Option<usize> {
    let count = subtitle
        .trim()
        .strip_suffix(" items")
        .or_else(|| subtitle.trim().strip_suffix(" item"))?;
    count.parse().ok()
}

/// Core search hits carry display-ready English subtitles for media-kind
/// fallbacks and saved-playlist item counts. Localize those tokens on the UI
/// side while keeping free-form subtitles (paths, tags, history positions).
fn localized_hit_subtitle(locale: Locale, hit: &GlobalSearchHit) -> String {
    match hit.kind {
        GlobalSearchKind::Library | GlobalSearchKind::Favorite => {
            if let Some(media_kind) = raw_media_kind_token(&hit.subtitle) {
                return media_kind_label(locale, media_kind).to_string();
            }
            if hit.kind == GlobalSearchKind::Favorite
                && let Some(media_kind) = hit.media_kind
            {
                return media_kind_label(locale, media_kind).to_string();
            }
            hit.subtitle.clone()
        }
        GlobalSearchKind::SavedPlaylist => {
            let Some(count) = saved_playlist_item_count(&hit.subtitle) else {
                return hit.subtitle.clone();
            };
            let key = if count == 1 {
                Key::ItemCountOne
            } else {
                Key::ItemCountMany
            };
            locale.fmt(key, &[&count.to_string()])
        }
        GlobalSearchKind::Queue | GlobalSearchKind::History => hit.subtitle.clone(),
    }
}

const GLOBAL_SEARCH_FILTERS: [Option<GlobalSearchKind>; 6] = [
    None,
    Some(GlobalSearchKind::Queue),
    Some(GlobalSearchKind::Library),
    Some(GlobalSearchKind::Favorite),
    Some(GlobalSearchKind::History),
    Some(GlobalSearchKind::SavedPlaylist),
];

fn filter_label(locale: Locale, filter: Option<GlobalSearchKind>) -> &'static str {
    match filter {
        None => i18n::translate(locale, Key::All),
        Some(kind) => kind_label(locale, kind),
    }
}

pub(crate) fn render_global_search(
    view: &PlayerView,
    modal: &GlobalSearchModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let hits = modal.results.filtered_hits(modal.filter);
    let selected = modal.selected.min(hits.len().saturating_sub(1));

    let filters = GLOBAL_SEARCH_FILTERS
        .into_iter()
        .enumerate()
        .map(|(index, kind)| {
            let active = modal.filter == kind;
            choice_button(
                ("global-search-filter", index),
                filter_label(locale, kind),
                active,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Modal::GlobalSearch(modal)) = &mut this.modal {
                    modal.filter = kind;
                    modal.selected = 0;
                    modal.scroll_handle.scroll_to_item(0);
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
                                .child(localized_hit_subtitle(locale, &hit)),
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

impl PlayerView {
    fn global_search_hits_for_modal(&self, modal: &GlobalSearchModal) -> Vec<GlobalSearchHit> {
        modal.results.filtered_hits(modal.filter)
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
        let hits = self.global_search_hits_for_modal(modal);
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
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    this.activate_global_search_selection(false, window, cx);
                }
                InputEvent::Change => {
                    let query = input.read(cx).value().trim().to_string();
                    let hits = this.controller.global_search(&query);
                    if let Some(Modal::GlobalSearch(modal)) = &mut this.modal {
                        modal.results = GlobalSearchResults { query, hits };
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
                                modal.scroll_handle.scroll_to_item(modal.selected);
                            }
                            cx.notify();
                            true
                        }
                        "down" => {
                            let hits = match this.modal.as_ref() {
                                Some(Modal::GlobalSearch(modal)) => {
                                    modal.results.filtered_hits(modal.filter)
                                }
                                _ => Vec::new(),
                            };
                            if let Some(Modal::GlobalSearch(modal)) = &mut this.modal
                                && !hits.is_empty()
                            {
                                modal.selected = (modal.selected + 1).min(hits.len() - 1);
                                modal.scroll_handle.scroll_to_item(modal.selected);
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
        let initial_hits = self.controller.global_search("");
        self.modal = Some(Modal::GlobalSearch(GlobalSearchModal {
            input: input.clone(),
            filter: None,
            selected: 0,
            results: GlobalSearchResults {
                query: String::new(),
                hits: initial_hits,
            },
            scroll_handle: ScrollHandle::new(),
            _subscription: subscription,
            _keystroke_subscription: keystroke_subscription,
        }));
        input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: GlobalSearchKind, title: &str) -> GlobalSearchHit {
        GlobalSearchHit {
            kind,
            title: title.to_string(),
            uri: format!("file:///tmp/{title}"),
            subtitle: String::new(),
            source: None,
            playlist_id: None,
            media_kind: None,
            duration_secs: None,
        }
    }

    #[test]
    fn all_search_kind_labels_are_localized_and_match_filter_labels() {
        let expected = [
            (GlobalSearchKind::Queue, "Queue", "队列"),
            (GlobalSearchKind::Library, "Library", "媒体库"),
            (GlobalSearchKind::Favorite, "Favorites", "收藏"),
            (GlobalSearchKind::History, "History", "历史"),
            (GlobalSearchKind::SavedPlaylist, "Playlist", "播放列表"),
        ];
        for (kind, en, zh) in expected {
            assert_eq!(kind_label(Locale::En, kind), en);
            assert_eq!(kind_label(Locale::ZhCn, kind), zh);
            for locale in Locale::ALL {
                let label = kind_label(locale, kind);
                assert!(!label.trim().is_empty());
                assert_eq!(filter_label(locale, Some(kind)), label);
            }
        }
        for locale in Locale::ALL {
            assert_eq!(
                filter_label(locale, None),
                i18n::translate(locale, Key::All)
            );
        }
        assert!(GLOBAL_SEARCH_FILTERS.contains(&Some(GlobalSearchKind::SavedPlaylist)));
    }

    #[test]
    fn search_subtitles_localize_media_kind_and_playlist_counts() {
        let library_video = GlobalSearchHit {
            subtitle: "Video".to_string(),
            media_kind: Some(MediaKind::Video),
            ..hit(GlobalSearchKind::Library, "Clip")
        };
        assert_eq!(localized_hit_subtitle(Locale::En, &library_video), "Video");
        assert_eq!(localized_hit_subtitle(Locale::ZhCn, &library_video), "视频");

        let library_audio = GlobalSearchHit {
            subtitle: "Audio".to_string(),
            media_kind: Some(MediaKind::Audio),
            ..hit(GlobalSearchKind::Library, "Song")
        };
        assert_eq!(localized_hit_subtitle(Locale::ZhCn, &library_audio), "音频");

        let library_artist = GlobalSearchHit {
            subtitle: "夜曲".to_string(),
            media_kind: Some(MediaKind::Audio),
            ..hit(GlobalSearchKind::Library, "Song")
        };
        assert_eq!(
            localized_hit_subtitle(Locale::ZhCn, &library_artist),
            "夜曲"
        );

        let favorite = GlobalSearchHit {
            subtitle: "Audio".to_string(),
            media_kind: Some(MediaKind::Audio),
            ..hit(GlobalSearchKind::Favorite, "Song")
        };
        assert_eq!(localized_hit_subtitle(Locale::En, &favorite), "Audio");
        assert_eq!(localized_hit_subtitle(Locale::ZhCn, &favorite), "音频");

        let playlist = GlobalSearchHit {
            subtitle: "3 items".to_string(),
            ..hit(GlobalSearchKind::SavedPlaylist, "Mix")
        };
        assert_eq!(localized_hit_subtitle(Locale::En, &playlist), "3 items");
        assert_eq!(localized_hit_subtitle(Locale::ZhCn, &playlist), "3 个项目");
        let single_playlist = GlobalSearchHit {
            subtitle: "1 items".to_string(),
            ..hit(GlobalSearchKind::SavedPlaylist, "Single")
        };
        assert_eq!(
            localized_hit_subtitle(Locale::En, &single_playlist),
            "1 item"
        );
        assert_eq!(
            localized_hit_subtitle(Locale::ZhCn, &single_playlist),
            "1 个项目"
        );

        let queue = GlobalSearchHit {
            subtitle: "movie.mkv".to_string(),
            media_kind: Some(MediaKind::Video),
            ..hit(GlobalSearchKind::Queue, "movie")
        };
        assert_eq!(localized_hit_subtitle(Locale::ZhCn, &queue), "movie.mkv");
        let history = GlobalSearchHit {
            subtitle: "0:10 / 1:00".to_string(),
            ..hit(GlobalSearchKind::History, "Episode")
        };
        assert_eq!(
            localized_hit_subtitle(Locale::ZhCn, &history),
            "0:10 / 1:00"
        );
        let unknown_playlist = GlobalSearchHit {
            subtitle: "custom summary".to_string(),
            ..hit(GlobalSearchKind::SavedPlaylist, "Custom")
        };
        assert_eq!(
            localized_hit_subtitle(Locale::ZhCn, &unknown_playlist),
            "custom summary"
        );
    }

    #[test]
    fn cached_results_filter_without_requerying() {
        let results = GlobalSearchResults {
            query: "night".to_string(),
            hits: vec![
                hit(GlobalSearchKind::Library, "Night One"),
                hit(GlobalSearchKind::Favorite, "Night Two"),
                hit(GlobalSearchKind::Queue, "Night Three"),
            ],
        };
        assert_eq!(results.filtered_hits(None).len(), 3);
        let favorites = results.filtered_hits(Some(GlobalSearchKind::Favorite));
        assert_eq!(favorites.len(), 1);
        assert_eq!(favorites[0].title, "Night Two");
        assert_eq!(results.query, "night");
    }
}
