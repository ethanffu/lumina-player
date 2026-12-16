use super::*;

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

pub(crate) fn render_stats_tab(
    _view: &PlayerView,
    settings: &SettingsModal,
    locale: Locale,
    palette: UiPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let stats = &settings.cached_stats;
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
            .iter()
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
                    let stats = this.controller.playback_stats();
                    if let Some(Modal::Settings(settings)) = &mut this.modal {
                        settings.cached_stats = stats;
                    }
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
