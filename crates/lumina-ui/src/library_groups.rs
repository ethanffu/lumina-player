//! Library grouping pills (`Items / Artists / Albums`) and grouped audio
//! rendering with inline expansion, Play All and Enqueue All actions.

use std::path::Path;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::ActiveTheme;
use gpui_kit_assets::IconName;
use lumina_core::{
    AudioLibraryGroup, LibraryItem, MediaKind, MediaSource, format_duration, group_audio_by_album,
    group_audio_by_artist,
};

use crate::i18n::{self, Key, Locale};
use crate::player::PlayerView;
use crate::theme;

/// Active grouping mode for the Library sidebar tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibraryGrouping {
    #[default]
    Items,
    Artists,
    Albums,
}

impl LibraryGrouping {
    pub const ALL: [LibraryGrouping; 3] = [
        LibraryGrouping::Items,
        LibraryGrouping::Artists,
        LibraryGrouping::Albums,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Items => "items",
            Self::Artists => "artists",
            Self::Albums => "albums",
        }
    }

    fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Items => i18n::translate(locale, Key::LibraryGroupItems),
            Self::Artists => i18n::translate(locale, Key::LibraryGroupArtists),
            Self::Albums => i18n::translate(locale, Key::LibraryGroupAlbums),
        }
    }
}

struct GroupPalette {
    fg: Hsla,
    muted_fg: Hsla,
    border: Hsla,
    accent: Hsla,
    accent_soft: Hsla,
    hover: Hsla,
    subtle: Hsla,
}

fn palette(view: &PlayerView, cx: &Context<PlayerView>) -> GroupPalette {
    let theme = cx.theme();
    let colors = &theme.colors;
    let ui = theme::palette(cx, &view.controller.config().appearance);
    GroupPalette {
        fg: colors.sidebar_foreground,
        muted_fg: colors.muted_foreground,
        border: colors.sidebar_border,
        accent: ui.accent,
        accent_soft: ui.accent_soft_bg,
        hover: colors.list_hover,
        subtle: colors.muted,
    }
}

fn small_icon_action(
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    hover: Hsla,
    fg: Hsla,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(22.))
        .rounded_md()
        .text_size(px(12.))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(icon)
}

/// Render the `Items / Artists / Albums` grouping pill bar.
pub(crate) fn render_grouping_bar(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let locale = view.locale;
    let colors = palette(view, cx);
    let pills = LibraryGrouping::ALL
        .into_iter()
        .enumerate()
        .map(|(index, grouping)| {
            let active = view.library_grouping == grouping;
            div()
                .id(("library-grouping-pill", index))
                .flex()
                .items_center()
                .justify_center()
                .h(px(24.))
                .px(px(9.))
                .rounded_md()
                .border_1()
                .border_color(if active { colors.accent } else { colors.border })
                .when(active, |el| el.bg(colors.accent_soft))
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if active { colors.accent } else { colors.fg })
                .cursor_pointer()
                .hover(move |style| style.bg(colors.hover))
                .child(grouping.label(locale))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if this.library_grouping != grouping {
                        this.library_grouping = grouping;
                        this.expanded_library_group = None;
                        if grouping != LibraryGrouping::Items
                            && this.library_grid.mode == crate::library_grid::LibraryViewMode::Grid
                        {
                            this.library_grid.mode = crate::library_grid::LibraryViewMode::List;
                            this.clear_library_thumbnails(window);
                        }
                        cx.notify();
                    }
                }))
                .into_any_element()
        })
        .collect::<Vec<_>>();
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .children(pills)
        .into_any_element()
}

fn header_action(
    id: impl Into<gpui::ElementId>,
    label: String,
    icon: IconName,
    colors: &GroupPalette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> StatefulInteractiveElementType {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.))
        .px(px(6.))
        .py(px(3.))
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .text_size(px(10.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.fg)
        .cursor_pointer()
        .hover({
            let hover = colors.hover;
            move |style| style.bg(hover)
        })
        .child(div().text_size(px(11.)).child(icon))
        .child(label)
        .on_click(on_click)
}

type StatefulInteractiveElementType = gpui::Stateful<Div>;

fn render_group_item_row(
    group_index: usize,
    item_index: usize,
    item: &LibraryItem,
    colors: &GroupPalette,
    is_favorite: bool,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let title = if item.title.trim().is_empty() {
        item.source().display_name()
    } else {
        item.title.clone()
    };
    let subtitle = match (&item.artist, &item.album) {
        (Some(artist), Some(album)) => format!("{artist} · {album}"),
        (Some(artist), None) => artist.clone(),
        (None, Some(album)) => album.clone(),
        (None, None) => String::new(),
    };
    let source = item.source();
    let source_enqueue = source.clone();
    let favorite_uri = item.uri.clone();
    let favorite_title = title.clone();
    let favorite_kind = item.media_kind;
    let edit_path = if item.media_kind == MediaKind::Audio {
        source.local_path().map(Path::to_path_buf)
    } else {
        None
    };

    let mut row = div()
        .id(("library-group-item", group_index * 4096 + item_index))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .pl(px(18.))
        .pr(px(4.))
        .py(px(4.))
        .rounded_md()
        .hover({
            let hover = colors.hover;
            move |style| style.bg(hover)
        })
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
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.fg)
                        .child(title),
                )
                .when(!subtitle.is_empty(), |el| {
                    el.child(
                        div()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(colors.muted_fg)
                            .child(subtitle),
                    )
                }),
        )
        .child(
            small_icon_action(
                ("library-group-item-play", group_index * 4096 + item_index),
                IconName::Play,
                colors.subtle,
                colors.fg,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                let events = this.controller.open_source(source.clone());
                this.apply_and_show(events, cx);
            })),
        )
        .child(
            small_icon_action(
                (
                    "library-group-item-enqueue",
                    group_index * 4096 + item_index,
                ),
                IconName::Plus,
                colors.subtle,
                colors.fg,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                let events = this
                    .controller
                    .enqueue_sources(vec![source_enqueue.clone()]);
                this.apply_and_show(events, cx);
            })),
        )
        .child(
            small_icon_action(
                (
                    "library-group-item-favorite",
                    group_index * 4096 + item_index,
                ),
                crate::sidebar::favorite_heart_icon(is_favorite),
                colors.subtle,
                if is_favorite {
                    colors.accent
                } else {
                    colors.muted_fg
                },
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                let events =
                    this.controller
                        .toggle_favorite(&favorite_uri, &favorite_title, favorite_kind);
                this.apply_and_show(events, cx);
            })),
        );
    if let Some(path) = edit_path {
        row = row.child(
            small_icon_action(
                ("library-group-item-tags", group_index * 4096 + item_index),
                IconName::PencilLine,
                colors.subtle,
                colors.muted_fg,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_edit_tags_modal(path.clone(), None, window, cx);
            })),
        );
    }
    row.into_any_element()
}

fn render_group_header(
    group_index: usize,
    group: &AudioLibraryGroup,
    expanded: bool,
    colors: &GroupPalette,
    locale: Locale,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let count = group.item_count.to_string();
    let duration = format_duration(group.total_duration_secs);
    let summary = if group.item_count == 1 {
        locale.fmt(Key::LibraryGroupTracksOne, &[&count, &duration])
    } else {
        locale.fmt(Key::LibraryGroupTracksMany, &[&count, &duration])
    };
    let key = group.name.clone();
    let sources: Vec<MediaSource> = group.items.iter().map(LibraryItem::source).collect();
    let sources_enqueue = sources.clone();
    let group_name = group.name.clone();
    let subtitle = group.subtitle.clone();

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .py(px(5.))
        .rounded_md()
        .hover({
            let hover = colors.hover;
            move |style| style.bg(hover)
        })
        .child(
            div()
                .id(("library-group-toggle", group_index))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.))
                .flex_1()
                .min_w(px(0.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let entry_key = format!("{}:{key}", this.library_grouping.as_str());
                    if this.expanded_library_group.as_deref() == Some(entry_key.as_str()) {
                        this.expanded_library_group = None;
                    } else {
                        this.expanded_library_group = Some(entry_key);
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(colors.muted_fg)
                        .child(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        }),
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
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(colors.fg)
                                .child(group_name),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_size(px(10.))
                                .text_color(colors.muted_fg)
                                .child(if subtitle.is_empty() {
                                    summary
                                } else {
                                    format!("{subtitle} · {summary}")
                                }),
                        ),
                ),
        )
        .child(header_action(
            ("library-group-play-all", group_index),
            i18n::translate(locale, Key::PlayAll).to_string(),
            IconName::Play,
            colors,
            cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                if sources.is_empty() {
                    return;
                }
                let events = this.controller.load_playlist_and_play(sources.clone(), 0);
                this.apply_and_show(events, cx);
            }),
        ))
        .child(header_action(
            ("library-group-enqueue-all", group_index),
            i18n::translate(locale, Key::EnqueueAll).to_string(),
            IconName::Plus,
            colors,
            cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                if sources_enqueue.is_empty() {
                    return;
                }
                let events = this.controller.enqueue_sources(sources_enqueue.clone());
                this.apply_and_show(events, cx);
            }),
        ))
        .into_any_element()
}

/// Render the grouped Artist/Album lists for the current filtered library
/// items.
pub(crate) fn render_grouped_library(
    view: &PlayerView,
    items: &[LibraryItem],
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let colors = palette(view, cx);
    let grouping = view.library_grouping;
    let groups = match grouping {
        LibraryGrouping::Items => Vec::new(),
        LibraryGrouping::Artists => {
            group_audio_by_artist(items, i18n::translate(locale, Key::UnknownArtist))
        }
        LibraryGrouping::Albums => {
            group_audio_by_album(items, i18n::translate(locale, Key::UnknownAlbum))
        }
    };
    if groups.is_empty() {
        return div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .flex_1()
            .px(px(24.))
            .text_center()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg)
                    .child(i18n::translate(locale, Key::LibraryNoItems)),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(colors.muted_fg)
                    .child(i18n::translate(locale, Key::LibraryNoItemsHint)),
            )
            .into_any_element();
    }

    let rows = groups
        .iter()
        .enumerate()
        .map(|(group_index, group)| {
            let entry_key = format!("{}:{}", grouping.as_str(), group.name);
            let expanded = view.expanded_library_group.as_deref() == Some(entry_key.as_str());
            let header = render_group_header(group_index, group, expanded, &colors, locale, cx);
            let mut column = div().flex().flex_col().child(header);
            if expanded {
                let children = group
                    .items
                    .iter()
                    .enumerate()
                    .map(|(item_index, item)| {
                        render_group_item_row(
                            group_index,
                            item_index,
                            item,
                            &colors,
                            view.favorite_uris.contains(&item.uri),
                            cx,
                        )
                    })
                    .collect::<Vec<_>>();
                column = column.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .pb(px(4.))
                        .children(children),
                );
            }
            column.into_any_element()
        })
        .collect::<Vec<_>>();

    div()
        .id("library-groups-scroll")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(8.))
        .pb(px(10.))
        .children(rows)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouping_modes_have_stable_keys_and_labels() {
        assert_eq!(LibraryGrouping::default(), LibraryGrouping::Items);
        assert_eq!(LibraryGrouping::Items.as_str(), "items");
        assert_eq!(LibraryGrouping::Artists.as_str(), "artists");
        assert_eq!(LibraryGrouping::Albums.as_str(), "albums");
        assert_eq!(LibraryGrouping::ALL.len(), 3);
        for grouping in LibraryGrouping::ALL {
            for locale in crate::i18n::Locale::ALL {
                assert!(!grouping.label(locale).trim().is_empty());
            }
        }
    }
}
