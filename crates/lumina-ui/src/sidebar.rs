//! Collapsible right drawer with Playlist and History/Resume tabs.
//!
//! Colours come from the gpui-component theme so the drawer follows the
//! system light/dark appearance while the video HUD stays dark.

use std::collections::HashSet;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, ParentElement, Pixels,
    Render, StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use gpui_component::input::Input;
use gpui_component::{ActiveTheme, Sizable};
use gpui_kit_assets::IconName;
use lumina_core::{
    CustomSmartPlaylist, FavoriteEntry, HistoryEntry, LibraryItem, LibrarySortBy, MediaKind,
    MediaSource, PlaylistItem, PlaylistRecord, QueueSortBy, RepeatMode, SmartPlaylistKind,
    format_duration,
};

use crate::i18n::{self, Key, Locale, repeat_label};
use crate::library_grid;
use crate::modals::PlaylistNamePurpose;
use crate::player::PlayerView;
use crate::theme;

#[derive(Clone)]
struct DraggedQueueItem {
    index: usize,
    title: String,
}

struct DragGhost {
    title: String,
    bg: Hsla,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(6.))
            .rounded_md()
            .bg(self.bg)
            .border_1()
            .border_color(gpui::hsla(0.0, 0.0, 1.0, 0.18))
            .shadow_lg()
            .text_size(px(12.))
            .text_color(gpui::hsla(0.0, 0.0, 1.0, 0.92))
            .child(self.title.clone())
    }
}

/// Width of the slide-out drawer in logical pixels.
pub fn sidebar_width() -> Pixels {
    px(344.)
}

/// Build the set of currently favorited URIs from stored entries.
pub(crate) fn favorite_uri_set(
    entries: impl IntoIterator<Item = FavoriteEntry>,
) -> HashSet<String> {
    entries.into_iter().map(|favorite| favorite.uri).collect()
}

/// Resolve a Library sort-pill click, toggling the active Name / Duration
/// direction between ascending and descending.
pub(crate) fn next_library_sort(current: LibrarySortBy, clicked: LibrarySortBy) -> LibrarySortBy {
    match clicked {
        LibrarySortBy::TitleAsc => {
            if current == LibrarySortBy::TitleAsc {
                LibrarySortBy::TitleDesc
            } else {
                LibrarySortBy::TitleAsc
            }
        }
        LibrarySortBy::DurationDesc => {
            if current == LibrarySortBy::DurationDesc {
                LibrarySortBy::DurationAsc
            } else {
                LibrarySortBy::DurationDesc
            }
        }
        other => other,
    }
}

/// Sources to queue for Favorites Play All (the currently filtered list).
pub(crate) fn favorite_play_all_sources(favorites: &[FavoriteEntry]) -> Vec<MediaSource> {
    favorites
        .iter()
        .map(FavoriteEntry::source)
        .collect::<Vec<_>>()
}

pub(crate) fn favorite_heart_icon(is_favorite: bool) -> IconName {
    if is_favorite {
        IconName::Heart
    } else {
        IconName::HeartOff
    }
}

impl PlayerView {
    pub(crate) fn sync_favorite_uris(&mut self) {
        self.favorite_uris = favorite_uri_set(self.controller.favorites(""));
    }
}

/// Cached smart-playlist rows and expansion state in the Saved sidebar tab.
#[derive(Clone)]
pub(crate) struct SmartPlaylistState {
    pub(crate) kind: SmartPlaylistKind,
    pub(crate) items: Vec<LibraryItem>,
    pub(crate) expanded: bool,
}

/// Cached custom smart-playlist row, rule and expansion state in the Saved
/// sidebar tab.
#[derive(Clone)]
pub(crate) struct CustomSmartPlaylistState {
    pub(crate) playlist: CustomSmartPlaylist,
    pub(crate) items: Vec<LibraryItem>,
    pub(crate) expanded: bool,
}

/// Active tab in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Playlist,
    Library,
    Favorites,
    Saved,
    History,
    // --- Subtitle Study Tools ---
    Transcript,
}

#[derive(Clone, Copy)]
pub(crate) struct SidebarPalette {
    pub(crate) bg: Hsla,
    pub(crate) fg: Hsla,
    pub(crate) border: Hsla,
    pub(crate) accent: Hsla,
    pub(crate) accent_soft: Hsla,
    pub(crate) accent_fg: Hsla,
    pub(crate) muted_fg: Hsla,
    pub(crate) hover: Hsla,
    pub(crate) subtle: Hsla,
    pub(crate) menu_bg: Hsla,
}

fn palette(view: &PlayerView, cx: &Context<PlayerView>) -> SidebarPalette {
    let theme = cx.theme();
    let colors = &theme.colors;
    let ui = theme::palette(cx, &view.controller.config().appearance);
    SidebarPalette {
        bg: colors.sidebar,
        fg: colors.sidebar_foreground,
        border: colors.sidebar_border,
        accent: ui.accent,
        accent_soft: ui.accent_soft_bg,
        accent_fg: colors.sidebar_accent_foreground,
        muted_fg: colors.muted_foreground,
        hover: colors.list_hover,
        subtle: colors.muted,
        menu_bg: ui.menu_bg,
    }
}

fn tab_button(
    id: &'static str,
    label: &'static str,
    icon: IconName,
    active: bool,
    colors: &SidebarPalette,
    on_click: impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.))
        .px(px(5.))
        .py(px(4.))
        .rounded_md()
        .cursor_pointer()
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { colors.accent_fg } else { colors.fg })
        .when(active, |el| el.bg(colors.accent))
        .when(!active, |el| el.hover(move |s| s.bg(colors.hover)))
        .child(div().text_size(px(12.)).child(icon))
        .child(label)
        .on_click(on_click)
}

fn small_action(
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
        .size(px(24.))
        .rounded_md()
        .text_size(px(13.))
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(icon)
}

fn pill_button(
    id: &'static str,
    label: impl Into<String>,
    icon: Option<IconName>,
    colors: &SidebarPalette,
    on_click: impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .py(px(4.))
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.fg)
        .cursor_pointer()
        .hover(move |s| s.bg(colors.hover))
        .when_some(icon, |el, icon| {
            el.child(div().text_size(px(13.)).child(icon))
        })
        .child(label.into())
        .on_click(on_click)
}

fn empty_state(title: &str, hint: &str, colors: &SidebarPalette) -> AnyElement {
    div()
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
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(colors.muted_fg)
                .child(hint.to_string()),
        )
        .into_any_element()
}

fn render_playlist_tab(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let playlist = view.controller.playlist();
    let items: Vec<PlaylistItem> = playlist.items().to_vec();
    let current = playlist.current_index();
    let repeat = playlist.repeat_mode();
    let total = items.len();

    let locale = view.locale;
    let repeat_label = repeat_label(locale, repeat);
    let repeat_icon = match repeat {
        RepeatMode::Off => IconName::RepeatOff,
        RepeatMode::RepeatAll => IconName::Repeat,
        RepeatMode::RepeatOne => IconName::Repeat1,
        RepeatMode::Shuffle => IconName::Shuffle,
    };

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.))
        .px(px(12.))
        .pb(px(8.))
        .child(pill_button(
            "playlist-open-file",
            i18n::translate(locale, Key::PlaylistOpenFile),
            Some(IconName::FolderOpen),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_file_dialog(cx);
            }),
        ))
        .child(pill_button(
            "playlist-open-folder",
            i18n::translate(locale, Key::PlaylistOpenFolder),
            Some(IconName::Folder),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_folder_dialog(cx);
            }),
        ))
        .child(pill_button(
            "playlist-open-url",
            i18n::translate(locale, Key::PlaylistOpenUrl),
            Some(IconName::Link),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_url_modal(window, cx);
            }),
        ))
        .child(pill_button(
            "playlist-save",
            i18n::translate(locale, Key::PlaylistSave),
            Some(IconName::Save),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_playlist_name_modal(PlaylistNamePurpose::SaveQueue, None, window, cx);
            }),
        ))
        .child(pill_button(
            "playlist-import",
            i18n::translate(locale, Key::PlaylistImport),
            Some(IconName::Upload),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.import_m3u_dialog(cx);
            }),
        ))
        .child(pill_button(
            "playlist-export",
            i18n::translate(locale, Key::PlaylistExport),
            Some(IconName::Download),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.export_m3u_dialog(cx);
            }),
        ))
        .child(pill_button(
            "playlist-repeat",
            repeat_label,
            Some(repeat_icon),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.cycle_repeat_mode();
                this.apply_and_notify(events, cx);
            }),
        ))
        .child(pill_button(
            "playlist-clear",
            i18n::translate(locale, Key::PlaylistClear),
            Some(IconName::Trash),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.clear_playlist();
                this.apply_and_notify(events, cx);
            }),
        ));

    let filter = div()
        .px(px(12.))
        .pb(px(8.))
        .child(Input::new(&view.queue_filter).small().cleanable(true));

    let tools = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(4.))
        .px(px(12.))
        .pb(px(8.))
        .child(pill_button(
            "playlist-sort-az",
            "A–Z",
            None,
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.sort_queue(QueueSortBy::TitleAsc);
                this.apply_and_notify(events, cx);
            }),
        ))
        .child(pill_button(
            "playlist-sort-za",
            "Z–A",
            None,
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.sort_queue(QueueSortBy::TitleDesc);
                this.apply_and_notify(events, cx);
            }),
        ))
        .child(pill_button(
            "playlist-sort-duration",
            i18n::translate(locale, Key::QueueSortDuration),
            None,
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.sort_queue(QueueSortBy::DurationAsc);
                this.apply_and_notify(events, cx);
            }),
        ))
        .child(pill_button(
            "playlist-sort-reverse",
            i18n::translate(locale, Key::QueueReverse),
            None,
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.reverse_queue();
                this.apply_and_notify(events, cx);
            }),
        ))
        .child(pill_button(
            "playlist-deduplicate",
            i18n::translate(locale, Key::QueueDeduplicate),
            None,
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.deduplicate_queue();
                this.apply_and_notify(events, cx);
            }),
        ));

    let query = view.queue_filter.read(cx).value().trim().to_lowercase();
    let can_reorder = query.is_empty();
    let filtered: Vec<(usize, PlaylistItem)> = items
        .into_iter()
        .enumerate()
        .filter(|(_, item)| {
            query.is_empty()
                || item.title.to_lowercase().contains(&query)
                || item.source.display_name().to_lowercase().contains(&query)
        })
        .collect();

    let content: AnyElement = if total == 0 {
        empty_state(
            i18n::translate(locale, Key::PlaylistEmpty),
            i18n::translate(locale, Key::PlaylistEmptyHint),
            colors,
        )
    } else if filtered.is_empty() {
        empty_state(
            i18n::translate(locale, Key::NoMatchingItems),
            i18n::translate(locale, Key::NoMatchingQueueHint),
            colors,
        )
    } else {
        let rows = filtered.into_iter().map(|(index, item)| {
            let is_current = current == Some(index);
            let title = item.title.clone();
            let fg = if is_current {
                colors.accent_fg
            } else {
                colors.fg
            };
            let sub_fg = if is_current {
                colors.accent_fg
            } else {
                colors.muted_fg
            };
            let row_hover = if is_current {
                colors.accent
            } else {
                colors.hover
            };
            let mut row = div()
                .id(("playlist-row", index))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.))
                .px(px(8.))
                .py(px(6.))
                .rounded_md()
                .cursor_pointer()
                .when(is_current, |el| el.bg(colors.accent))
                .hover(move |s| s.bg(row_hover));
            if can_reorder {
                let drag_item = DraggedQueueItem {
                    index,
                    title: title.clone(),
                };
                let accent = colors.accent;
                let ghost_bg = colors.menu_bg;
                row = row
                    .child(
                        div()
                            .id(("playlist-drag", index))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .flex_shrink_0()
                            .rounded_sm()
                            .text_size(px(12.))
                            .text_color(sub_fg)
                            .cursor_pointer()
                            .hover(move |s| s.bg(colors.subtle))
                            .child(IconName::GripVertical)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                            }))
                            .on_drag(
                                drag_item,
                                move |drag: &DraggedQueueItem, _offset, _window, cx| {
                                    cx.new(move |_| DragGhost {
                                        title: drag.title.clone(),
                                        bg: ghost_bg,
                                    })
                                },
                            ),
                    )
                    .drag_over::<DraggedQueueItem>(move |style, drag, _, _| {
                        if drag.index > index {
                            style.border_t_2().border_color(accent)
                        } else if drag.index < index {
                            style.border_b_2().border_color(accent)
                        } else {
                            style
                        }
                    })
                    .on_drop(
                        cx.listener(move |this, drag: &DraggedQueueItem, _window, cx| {
                            cx.stop_propagation();
                            if drag.index == index {
                                return;
                            }
                            let events = this.controller.move_playlist_item(drag.index, index);
                            this.apply_and_notify(events, cx);
                        }),
                    );
            }
            row = row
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
                                .font_weight(if is_current {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(fg)
                                .child(format!("{}. {}", index + 1, title)),
                        )
                        .when_some(item.duration_secs, |el, duration| {
                            el.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(sub_fg)
                                    .child(format_duration(duration)),
                            )
                        }),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let events = this.controller.play_index(index);
                    this.apply_and_show(events, cx);
                }));
            if index > 0 {
                row = row.child(
                    small_action(
                        ("playlist-up", index),
                        IconName::ChevronUp,
                        colors.subtle,
                        fg,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _window, cx| {
                            cx.stop_propagation();
                            let events = this.controller.move_playlist_item(index, index - 1);
                            this.apply_and_notify(events, cx);
                        },
                    )),
                );
            }
            if index + 1 < total {
                row = row.child(
                    small_action(
                        ("playlist-down", index),
                        IconName::ChevronDown,
                        colors.subtle,
                        fg,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _window, cx| {
                            cx.stop_propagation();
                            let events = this.controller.move_playlist_item(index, index + 1);
                            this.apply_and_notify(events, cx);
                        },
                    )),
                );
            }
            row.child(
                small_action(
                    ("playlist-remove", index),
                    IconName::Close,
                    colors.subtle,
                    fg,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let events = this.controller.remove_playlist_item(index);
                    this.apply_and_notify(events, cx);
                })),
            )
        });

        div()
            .id("playlist-scroll")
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
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .child(filter)
        .child(tools)
        .child(content)
        .into_any_element()
}

fn smart_playlist_label(locale: Locale, kind: SmartPlaylistKind) -> &'static str {
    let key = match kind {
        SmartPlaylistKind::RecentlyAdded => Key::SmartPlaylistRecentlyAdded,
        SmartPlaylistKind::MostPlayed => Key::SmartPlaylistMostPlayed,
        SmartPlaylistKind::UnwatchedVideos => Key::SmartPlaylistUnwatchedVideos,
        SmartPlaylistKind::InProgress => Key::SmartPlaylistInProgress,
    };
    i18n::translate(locale, key)
}

fn labeled_action_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    icon: IconName,
    colors: &SidebarPalette,
    on_click: impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.))
        .px(px(5.))
        .py(px(3.))
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .text_size(px(10.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.fg)
        .cursor_pointer()
        .hover(move |s| s.bg(colors.hover))
        .child(div().text_size(px(11.)).child(icon))
        .child(label.into())
        .on_click(on_click)
}

fn render_smart_playlists_section(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let section_expanded = view.smart_playlists_expanded;
    let header =
        div()
            .id("smart-playlists-header")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.))
            .mx(px(4.))
            .px(px(6.))
            .py(px(5.))
            .rounded_md()
            .cursor_pointer()
            .hover(move |s| s.bg(colors.hover))
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                this.toggle_smart_playlists_expanded(cx);
            }))
            .child(div().text_size(px(11.)).text_color(colors.muted_fg).child(
                if section_expanded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
            ))
            .child(div().text_size(px(12.)).child(IconName::Library))
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.fg)
                    .child(i18n::translate(locale, Key::SmartPlaylists)),
            );

    let mut section = div().flex().flex_col().px(px(4.)).pb(px(4.)).child(header);
    if !section_expanded {
        return section.into_any_element();
    }

    let mut rows: Vec<AnyElement> = view
        .smart_playlists
        .iter()
        .enumerate()
        .map(|(kind_index, state)| {
            let kind = state.kind;
            let expanded = state.expanded;
            let items = state.items.clone();
            let count = if items.len() == 1 {
                locale.fmt(Key::ItemCountOne, &[&items.len().to_string()])
            } else {
                locale.fmt(Key::ItemCountMany, &[&items.len().to_string()])
            };
            let has_items = !items.is_empty();
            let header = div()
                .flex()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap(px(4.))
                .px(px(4.))
                .py(px(4.))
                .rounded_md()
                .child(
                    div()
                        .id(("smart-playlist-toggle", kind_index))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .flex_1()
                        .min_w(px(0.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            cx.stop_propagation();
                            this.toggle_smart_playlist_expanded(kind, cx);
                        }))
                        .child(div().text_size(px(10.5)).text_color(colors.muted_fg).child(
                            if expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            },
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w(px(0.))
                                .gap(px(1.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.fg)
                                        .child(smart_playlist_label(locale, kind)),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .text_color(colors.muted_fg)
                                        .child(count),
                                ),
                        ),
                )
                .when(has_items, |el| {
                    el.child(labeled_action_button(
                        ("smart-playlist-play", kind_index),
                        i18n::translate(locale, Key::PlayAll),
                        IconName::Play,
                        colors,
                        cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            cx.stop_propagation();
                            let events = this.controller.play_smart_playlist(kind);
                            this.apply_and_show(events, cx);
                        }),
                    ))
                    .child(labeled_action_button(
                        ("smart-playlist-enqueue", kind_index),
                        i18n::translate(locale, Key::Enqueue),
                        IconName::Plus,
                        colors,
                        cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            cx.stop_propagation();
                            let events = this.controller.enqueue_smart_playlist(kind);
                            this.apply_and_show(events, cx);
                        }),
                    ))
                });

            let mut column = div().flex().flex_col().child(header);
            if expanded {
                let item_rows: AnyElement = if items.is_empty() {
                    div()
                        .px(px(24.))
                        .pb(px(5.))
                        .text_size(px(10.5))
                        .text_color(colors.muted_fg)
                        .child(i18n::translate(locale, Key::SmartPlaylistEmpty))
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .pl(px(22.))
                        .pr(px(4.))
                        .pb(px(5.))
                        .children(items.into_iter().enumerate().map(|(position, item)| {
                            let source = item.source();
                            let title = if item.title.trim().is_empty() {
                                source.display_name()
                            } else {
                                item.title
                            };
                            div()
                                .id(("smart-playlist-item", kind_index * 1000 + position))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.))
                                .px(px(4.))
                                .py(px(2.))
                                .rounded_md()
                                .cursor_pointer()
                                .hover(move |s| s.bg(colors.hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    cx.stop_propagation();
                                    let events = this
                                        .controller
                                        .load_playlist_and_play(vec![source.clone()], 0);
                                    this.apply_and_show(events, cx);
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .truncate()
                                        .text_size(px(11.))
                                        .text_color(colors.fg)
                                        .child(title),
                                )
                                .into_any_element()
                        }))
                        .into_any_element()
                };
                column = column.child(item_rows);
            }
            column.into_any_element()
        })
        .collect();

    for state in &view.custom_smart_playlists {
        let id = state.playlist.id;
        let name = state.playlist.name.clone();
        let rule = state.playlist.clone();
        let duplicate_rule = state.playlist.clone();
        let expanded = state.expanded;
        let items = state.items.clone();
        let count = if items.len() == 1 {
            locale.fmt(Key::ItemCountOne, &[&items.len().to_string()])
        } else {
            locale.fmt(Key::ItemCountMany, &[&items.len().to_string()])
        };
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap(px(4.))
            .px(px(4.))
            .py(px(4.))
            .rounded_md()
            .child(
                div()
                    .id(("custom-smart-playlist-toggle", id as usize))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.))
                    .flex_1()
                    .min_w(px(0.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        cx.stop_propagation();
                        this.toggle_custom_smart_playlist_expanded(id, cx);
                    }))
                    .child(div().text_size(px(10.5)).text_color(colors.muted_fg).child(
                        if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.))
                            .gap(px(1.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(colors.fg)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(colors.muted_fg)
                                    .child(count),
                            ),
                    ),
            )
            .child(labeled_action_button(
                ("custom-smart-playlist-play", id as usize),
                i18n::translate(locale, Key::PlayAll),
                IconName::Play,
                colors,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let events = this.controller.play_custom_smart_playlist(id);
                    this.apply_and_show(events, cx);
                }),
            ))
            .child(labeled_action_button(
                ("custom-smart-playlist-enqueue", id as usize),
                i18n::translate(locale, Key::Enqueue),
                IconName::Plus,
                colors,
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let events = this.controller.enqueue_custom_smart_playlist(id);
                    this.apply_and_show(events, cx);
                }),
            ))
            .child(
                small_action(
                    ("custom-smart-playlist-edit", id as usize),
                    IconName::PencilLine,
                    colors.subtle,
                    colors.fg,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_custom_smart_playlist_modal(Some(rule.clone()), window, cx);
                })),
            )
            .child(
                small_action(
                    ("custom-smart-playlist-duplicate", id as usize),
                    IconName::Copy,
                    colors.subtle,
                    colors.fg,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_duplicate_custom_smart_playlist_modal(
                        duplicate_rule.clone(),
                        window,
                        cx,
                    );
                })),
            )
            .child(
                small_action(
                    ("custom-smart-playlist-delete", id as usize),
                    IconName::Trash,
                    colors.subtle,
                    colors.muted_fg,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let events = this.controller.delete_custom_smart_playlist(id);
                    this.apply_and_show(events, cx);
                })),
            );

        let mut column = div().flex().flex_col().child(header);
        if expanded {
            let item_rows: AnyElement = if items.is_empty() {
                div()
                    .px(px(24.))
                    .pb(px(5.))
                    .text_size(px(10.5))
                    .text_color(colors.muted_fg)
                    .child(i18n::translate(locale, Key::SmartPlaylistEmpty))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .pl(px(22.))
                    .pr(px(4.))
                    .pb(px(5.))
                    .children(items.into_iter().enumerate().map(|(position, item)| {
                        let source = item.source();
                        let title = if item.title.trim().is_empty() {
                            source.display_name()
                        } else {
                            item.title
                        };
                        div()
                            .id((
                                "custom-smart-playlist-item",
                                (id as usize).wrapping_mul(1000).wrapping_add(position),
                            ))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.))
                            .px(px(4.))
                            .py(px(2.))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(colors.hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                cx.stop_propagation();
                                let events = this
                                    .controller
                                    .load_playlist_and_play(vec![source.clone()], 0);
                                this.apply_and_show(events, cx);
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(colors.fg)
                                    .child(title),
                            )
                            .into_any_element()
                    }))
                    .into_any_element()
            };
            column = column.child(item_rows);
        }
        rows.push(column.into_any_element());
    }

    section = section.children(rows);
    section.into_any_element()
}

fn render_saved_tab(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let playlists: Vec<PlaylistRecord> = view.saved_playlists.clone();
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.))
        .px(px(12.))
        .pb(px(8.))
        .child(pill_button(
            "saved-new-playlist",
            i18n::translate(locale, Key::SavedNewPlaylist),
            Some(IconName::Plus),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_playlist_name_modal(PlaylistNamePurpose::Create, None, window, cx);
            }),
        ))
        .child(pill_button(
            "saved-save-queue",
            i18n::translate(locale, Key::SavedSaveQueue),
            Some(IconName::Save),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_playlist_name_modal(PlaylistNamePurpose::SaveQueue, None, window, cx);
            }),
        ))
        .child(pill_button(
            "saved-new-smart-playlist",
            i18n::translate(locale, Key::SmartPlaylistNew),
            Some(IconName::Plus),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_custom_smart_playlist_modal(None, window, cx);
            }),
        ));

    let smart_section = render_smart_playlists_section(view, colors, cx);
    let playlist_rows: Vec<AnyElement> = if playlists.is_empty() {
        vec![
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(12.))
                .py(px(12.))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.fg)
                        .child(i18n::translate(locale, Key::SavedEmpty)),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(colors.muted_fg)
                        .child(i18n::translate(locale, Key::SavedEmptyHint)),
                )
                .into_any_element(),
        ]
    } else {
        playlists
            .into_iter()
            .map(|playlist| {
                let id = playlist.id;
                let expanded = view.expanded_playlist == Some(id);
                let name = playlist.name.clone();
                let rename_name = name.clone();
                let count = if playlist.item_count == 1 {
                    locale.fmt(Key::ItemCountOne, &[&playlist.item_count.to_string()])
                } else {
                    locale.fmt(Key::ItemCountMany, &[&playlist.item_count.to_string()])
                };
                let row = div()
                    .id(("saved-playlist-row", id as usize))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded_md()
                    .hover(move |s| s.bg(colors.hover))
                    .child(
                        div()
                            .id(("saved-playlist-toggle", id as usize))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.))
                            .flex_1()
                            .min_w(px(0.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                cx.stop_propagation();
                                this.toggle_saved_playlist_expanded(id, cx);
                            }))
                            .child(div().text_size(px(11.)).text_color(colors.muted_fg).child(
                                if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                },
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w(px(0.))
                                    .gap(px(1.))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(colors.fg)
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(colors.muted_fg)
                                            .child(count),
                                    ),
                            ),
                    )
                    .child(
                        small_action(
                            ("saved-playlist-play", id as usize),
                            IconName::Play,
                            colors.subtle,
                            colors.fg,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _window, cx| {
                                cx.stop_propagation();
                                let events = this.controller.load_saved_playlist(id);
                                this.apply_and_show(events, cx);
                            },
                        )),
                    )
                    .child(
                        small_action(
                            ("saved-playlist-add-current", id as usize),
                            IconName::Plus,
                            colors.subtle,
                            colors.fg,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _window, cx| {
                                cx.stop_propagation();
                                let events = this.controller.add_current_to_playlist(id);
                                this.apply_and_show(events, cx);
                            },
                        )),
                    )
                    .child(
                        small_action(
                            ("saved-playlist-rename", id as usize),
                            IconName::PencilLine,
                            colors.subtle,
                            colors.fg,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_playlist_name_modal(
                                    PlaylistNamePurpose::Rename(id),
                                    Some(rename_name.clone()),
                                    window,
                                    cx,
                                );
                            },
                        )),
                    )
                    .child(
                        small_action(
                            ("saved-playlist-delete", id as usize),
                            IconName::Trash,
                            colors.subtle,
                            colors.muted_fg,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _window, cx| {
                                cx.stop_propagation();
                                let events = this.controller.delete_saved_playlist(id);
                                this.apply_and_show(events, cx);
                            },
                        )),
                    );

                let mut column = div().flex().flex_col().child(row);
                if expanded {
                    let preview_rows = if view.expanded_playlist_items.is_empty() {
                        div()
                            .px(px(26.))
                            .pb(px(6.))
                            .text_size(px(11.))
                            .text_color(colors.muted_fg)
                            .child(i18n::translate(locale, Key::EmptyPlaylist))
                            .into_any_element()
                    } else {
                        let items = view.expanded_playlist_items.clone();
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .pl(px(24.))
                            .pr(px(8.))
                            .pb(px(6.))
                            .children(items.into_iter().enumerate().map(|(position, item)| {
                                div()
                                    .id(("saved-item-row", position))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.))
                                    .px(px(4.))
                                    .py(px(2.))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(colors.hover))
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
                                            cx.stop_propagation();
                                            let events = this
                                                .controller
                                                .load_saved_playlist_track(id, position);
                                            this.apply_and_show(events, cx);
                                        },
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .truncate()
                                            .text_size(px(11.5))
                                            .text_color(colors.fg)
                                            .child(item.title),
                                    )
                                    .child(
                                        small_action(
                                            ("saved-item-remove", position),
                                            IconName::Close,
                                            colors.subtle,
                                            colors.muted_fg,
                                        )
                                        .on_click(
                                            cx.listener(
                                                move |this, _: &ClickEvent, _window, cx| {
                                                    cx.stop_propagation();
                                                    let events = this
                                                        .controller
                                                        .remove_saved_playlist_item(id, position);
                                                    this.apply_and_show(events, cx);
                                                },
                                            ),
                                        ),
                                    )
                                    .into_any_element()
                            }))
                            .into_any_element()
                    };
                    column = column.child(preview_rows);
                }
                column.into_any_element()
            })
            .collect()
    };

    let content = div()
        .id("saved-scroll")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(8.))
        .pb(px(10.))
        .child(smart_section)
        .child(div().mx(px(4.)).my(px(3.)).h(px(1.)).bg(colors.border))
        .children(playlist_rows)
        .into_any_element();

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .child(content)
        .into_any_element()
}

fn render_history_tab(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let entries: Vec<HistoryEntry> = view.history.clone();
    let total = entries.len();
    let query = view.history_filter.read(cx).value().trim().to_lowercase();
    let filtered: Vec<(usize, HistoryEntry)> = entries
        .into_iter()
        .enumerate()
        .filter(|(_, entry)| {
            if query.is_empty() {
                return true;
            }
            let title = if entry.title.trim().is_empty() {
                entry.source().display_name()
            } else {
                entry.title.clone()
            };
            title.to_lowercase().contains(&query) || entry.uri.to_lowercase().contains(&query)
        })
        .collect();
    let mut header =
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(14.))
            .pb(px(8.))
            .child(div().text_size(px(11.5)).text_color(colors.muted_fg).child(
                if query.is_empty() {
                    locale.fmt(Key::RecentItems, &[&total.to_string()])
                } else {
                    locale.fmt(
                        Key::RecentItemsFiltered,
                        &[&filtered.len().to_string(), &total.to_string()],
                    )
                },
            ));
    if total > 0 {
        header = header.child(pill_button(
            "history-clear",
            i18n::translate(locale, Key::Clear),
            Some(IconName::Trash),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let events = this.controller.clear_history();
                this.reload_history(cx);
                this.apply_and_notify(events, cx);
            }),
        ));
    }
    let filter = div()
        .px(px(12.))
        .pb(px(8.))
        .child(Input::new(&view.history_filter).small().cleanable(true));

    let content: AnyElement = if total == 0 {
        empty_state(
            i18n::translate(locale, Key::HistoryEmpty),
            i18n::translate(locale, Key::HistoryEmptyHint),
            colors,
        )
    } else if filtered.is_empty() {
        empty_state(
            i18n::translate(locale, Key::HistoryNoMatches),
            i18n::translate(locale, Key::HistoryNoMatchesHint),
            colors,
        )
    } else {
        let rows = filtered.into_iter().map(|(index, entry)| {
            let progress = entry.progress().clamp(0.0, 1.0);
            let uri = entry.uri.clone();
            let title = if entry.title.trim().is_empty() {
                entry.source().display_name()
            } else {
                entry.title.clone()
            };
            let plays = if entry.play_count == 1 {
                locale.fmt(Key::PlayCountOne, &[&entry.play_count.to_string()])
            } else {
                locale.fmt(Key::PlayCountMany, &[&entry.play_count.to_string()])
            };
            let detail = if entry.duration_secs > 0.0 {
                locale.fmt(
                    Key::HistoryDetailWithDuration,
                    &[
                        &((progress * 100.0).round() as u32).to_string(),
                        &format_duration(entry.position_secs),
                        &format_duration(entry.duration_secs),
                        &plays,
                    ],
                )
            } else {
                locale.fmt(
                    Key::HistoryDetailNoDuration,
                    &[&format_duration(entry.position_secs), &plays],
                )
            };
            let source = entry.source();
            div()
                .id(("history-row", index))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .py(px(7.))
                .rounded_md()
                .cursor_pointer()
                .hover(move |s| s.bg(colors.hover))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(4.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.fg)
                                .child(title),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(3.))
                                .rounded_full()
                                .bg(colors.subtle)
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left_0()
                                        .w(relative(progress.max(0.015)))
                                        .rounded_full()
                                        .bg(colors.accent),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(colors.muted_fg)
                                .child(detail),
                        ),
                )
                .child(
                    small_action(
                        ("history-remove", index),
                        IconName::Trash,
                        colors.subtle,
                        colors.muted_fg,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _window, cx| {
                            cx.stop_propagation();
                            let events = this.controller.delete_history(&uri);
                            this.apply_and_notify(events, cx);
                        },
                    )),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    let events = this.controller.open_source(source.clone());
                    this.apply_and_show(events, cx);
                }))
        });

        div()
            .id("history-scroll")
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
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .child(filter)
        .child(content)
        .into_any_element()
}

fn media_kind_icon(kind: MediaKind) -> IconName {
    match kind {
        MediaKind::Video => IconName::Film,
        MediaKind::Audio => IconName::Music,
    }
}

fn media_kind_label(locale: Locale, kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Video => i18n::translate(locale, Key::Video),
        MediaKind::Audio => i18n::translate(locale, Key::Audio),
    }
}

/// Compact resolution badge label for a known video height (`4K`, `1080p`, ...).
pub(crate) fn resolution_badge(video_height: Option<u32>) -> Option<String> {
    let height = video_height?;
    if height == 0 {
        return None;
    }
    if height >= 4320 {
        Some("8K".to_string())
    } else if height >= 2160 {
        Some("4K".to_string())
    } else {
        Some(format!("{height}p"))
    }
}

/// Up to `max_pills` inline tag labels plus the number of overflow tags.
pub(crate) fn tag_pill_summary(tags: &[String], max_pills: usize) -> (Vec<&str>, usize) {
    let max_pills = max_pills.max(1);
    if tags.len() <= max_pills {
        (tags.iter().map(String::as_str).collect(), 0)
    } else {
        (
            tags.iter().take(max_pills).map(String::as_str).collect(),
            tags.len() - max_pills,
        )
    }
}

struct LibraryRowBadges<'a> {
    favorite: bool,
    watched: bool,
    tags: &'a [String],
}

fn render_library_item_row(
    item: &LibraryItem,
    index: usize,
    colors: &SidebarPalette,
    locale: Locale,
    badges: LibraryRowBadges<'_>,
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
        (None, None) => media_kind_label(locale, item.media_kind).to_string(),
    };
    let resolution = resolution_badge(item.video_height);
    let (tag_labels, tag_overflow) = tag_pill_summary(badges.tags, 3);
    let watched = badges.watched;
    let is_favorite = badges.favorite;
    let source = item.source();
    let source_enqueue = source.clone();
    let favorite_uri = item.uri.clone();
    let favorite_title = title.clone();
    let favorite_kind = item.media_kind;
    // --- Audio Visuals, Tags & Groups ---
    let edit_tags_path = if item.media_kind == MediaKind::Audio {
        item.source().local_path().map(|path| path.to_path_buf())
    } else {
        None
    };
    div()
        .id(("library-item-row", index))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(6.))
        .rounded_md()
        .hover(move |s| s.bg(colors.hover))
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(13.))
                .text_color(colors.muted_fg)
                .child(media_kind_icon(item.media_kind)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(colors.fg)
                                .child(title.clone()),
                        )
                        .when(watched, |el| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(14.))
                                    .rounded_full()
                                    .bg(colors.accent)
                                    .text_size(px(9.))
                                    .text_color(colors.accent_fg)
                                    .child("✓"),
                            )
                        })
                        .when_some(resolution, |el, label| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(colors.border)
                                    .bg(colors.subtle)
                                    .text_size(px(8.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(colors.muted_fg)
                                    .child(label),
                            )
                        }),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(colors.muted_fg)
                        .child(subtitle),
                )
                .when(!tag_labels.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap(px(2.))
                            .children(tag_labels.into_iter().map(|tag| {
                                div()
                                    .px(px(3.))
                                    .rounded_sm()
                                    .bg(colors.accent_soft)
                                    .text_size(px(8.5))
                                    .text_color(colors.accent)
                                    .child(format!("#{tag}"))
                                    .into_any_element()
                            }))
                            .when(tag_overflow > 0, |el| {
                                el.child(
                                    div()
                                        .px(px(3.))
                                        .rounded_sm()
                                        .bg(colors.subtle)
                                        .text_size(px(8.5))
                                        .text_color(colors.muted_fg)
                                        .child(format!("+{tag_overflow}")),
                                )
                            }),
                    )
                }),
        )
        .child(
            small_action(
                ("library-item-play", index),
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
            small_action(
                ("library-item-enqueue", index),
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
            small_action(
                ("library-item-favorite", index),
                favorite_heart_icon(is_favorite),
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
        )
        // --- Audio Visuals, Tags & Groups ---
        .when_some(edit_tags_path, |el, path| {
            el.child(
                small_action(
                    ("library-item-edit-tags", index),
                    IconName::PencilLine,
                    colors.subtle,
                    colors.muted_fg,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_edit_tags_modal(path.clone(), None, window, cx);
                })),
            )
        })
        .into_any_element()
}

fn render_library_tab(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let folders = view.library_folders.clone();
    let items = view.library_items.clone();
    let total_folders = folders.len();
    let scanning = view.library_scan_count > 0;

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.))
        .px(px(12.))
        .pb(px(8.))
        .child(pill_button(
            "library-add-folder",
            i18n::translate(locale, Key::AddFolder),
            Some(IconName::FolderPlus),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.add_library_folder_dialog(cx);
            }),
        ))
        .child(pill_button(
            "library-rescan",
            if scanning {
                i18n::translate(locale, Key::Scanning)
            } else {
                i18n::translate(locale, Key::Rescan)
            },
            Some(IconName::RefreshCw),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                if this.library_scan_count > 0 {
                    return;
                }
                let folders = this.controller.library_folders();
                for folder in folders {
                    this.rescan_library_folder(folder.id, cx);
                }
                cx.notify();
            }),
        ));

    let folder_chips = folders.into_iter().map(|folder| {
        let id = folder.id;
        let name = std::path::Path::new(&folder.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| folder.path.clone());
        let count = if folder.item_count == 1 {
            locale.fmt(Key::ItemCountOne, &[&folder.item_count.to_string()])
        } else {
            locale.fmt(Key::ItemCountMany, &[&folder.item_count.to_string()])
        };
        div()
            .id(("library-folder-chip", id as usize))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.))
            .px(px(7.))
            .py(px(3.))
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.subtle)
            .text_size(px(10.5))
            .text_color(colors.fg)
            .child(
                div()
                    .max_w(px(150.))
                    .truncate()
                    .child(format!("{name} · {count}")),
            )
            .child(
                small_action(
                    ("library-folder-remove", id as usize),
                    IconName::Close,
                    colors.hover,
                    colors.muted_fg,
                )
                .size(px(16.))
                .text_size(px(10.))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let events = this.controller.remove_library_folder(id);
                    this.reload_library(cx);
                    this.apply_and_notify(events, cx);
                })),
            )
            .into_any_element()
    });

    let kind_filters = [
        (None, Key::All),
        (Some(MediaKind::Video), Key::Video),
        (Some(MediaKind::Audio), Key::Audio),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (kind, key))| {
        let active = view.library_kind_filter == kind;
        let mut chip = div()
            .id(("library-kind-filter", index))
            .flex()
            .items_center()
            .justify_center()
            .h(px(24.))
            .px(px(10.))
            .rounded_md()
            .border_1()
            .border_color(if active { colors.accent } else { colors.border })
            .when(active, |el| el.bg(colors.accent_soft))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if active { colors.accent } else { colors.fg })
            .cursor_pointer()
            .hover(move |s| s.bg(colors.hover))
            .child(i18n::translate(locale, key));
        chip = chip.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            cx.stop_propagation();
            this.library_kind_filter = kind;
            this.reload_library(cx);
            cx.notify();
        }));
        chip.into_any_element()
    });

    let sort_pills = [
        (
            LibrarySortBy::TitleAsc,
            Key::LibrarySortName,
            [LibrarySortBy::TitleAsc, LibrarySortBy::TitleDesc].as_slice(),
        ),
        (
            LibrarySortBy::RecentlyAdded,
            Key::LibrarySortRecent,
            [LibrarySortBy::RecentlyAdded].as_slice(),
        ),
        (
            LibrarySortBy::DurationDesc,
            Key::LibrarySortDuration,
            [LibrarySortBy::DurationDesc, LibrarySortBy::DurationAsc].as_slice(),
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (sort, key, active_for))| {
        let active = active_for.contains(&view.library_sort);
        div()
            .id(("library-sort-pill", index))
            .flex()
            .items_center()
            .justify_center()
            .h(px(24.))
            .px(px(10.))
            .rounded_md()
            .border_1()
            .border_color(if active { colors.accent } else { colors.border })
            .when(active, |el| el.bg(colors.accent_soft))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if active { colors.accent } else { colors.fg })
            .cursor_pointer()
            .hover(move |s| s.bg(colors.hover))
            .child(i18n::translate(locale, key))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                this.library_sort = next_library_sort(this.library_sort, sort);
                this.reload_library(cx);
                cx.notify();
            }))
            .into_any_element()
    })
    .collect::<Vec<_>>();

    let controls = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(12.))
        .pb(px(8.))
        .when(total_folders > 0, |el| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(folder_chips),
            )
        })
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .children(kind_filters),
        )
        // --- Audio Visuals, Tags & Groups ---
        .child(crate::library_groups::render_grouping_bar(view, cx))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .children(sort_pills)
                .child(
                    div()
                        .ml_auto()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded_md()
                        .bg(colors.subtle)
                        .text_size(px(10.))
                        .text_color(colors.muted_fg)
                        .child(locale.fmt(
                            Key::LibraryMatchedCount,
                            &[&view.library_total_count.max(items.len()).to_string()],
                        )),
                ),
        )
        .child(library_grid::render_library_filter_controls(
            view, colors, cx,
        ))
        .child(Input::new(&view.library_filter).small().cleanable(true));

    let content: AnyElement = if total_folders == 0 {
        empty_state(
            i18n::translate(locale, Key::LibraryNoFolders),
            i18n::translate(locale, Key::LibraryNoFoldersHint),
            colors,
        )
    } else if items.is_empty() {
        empty_state(
            i18n::translate(locale, Key::LibraryNoItems),
            i18n::translate(locale, Key::LibraryNoItemsHint),
            colors,
        )
    } else if view.library_grid.mode == library_grid::LibraryViewMode::Grid {
        library_grid::render_library_grid(view, colors, cx)
    } else if view.library_grouping != crate::library_groups::LibraryGrouping::Items {
        // --- Audio Visuals, Tags & Groups ---
        crate::library_groups::render_grouped_library(view, &items, cx)
    } else {
        let rows = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let watched = view.library_watched_uris.contains(&item.uri);
                let tags = view
                    .library_item_tags
                    .get(&item.uri)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let badges = LibraryRowBadges {
                    favorite: view.favorite_uris.contains(&item.uri),
                    watched,
                    tags,
                };
                render_library_item_row(item, index, colors, locale, badges, cx)
            })
            .collect::<Vec<_>>();
        div()
            .id("library-scroll")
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
    };

    let has_more = view.library_has_more;
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .child(controls)
        .child(content)
        .when(has_more, |el| {
            el.child(div().px(px(12.)).pb(px(10.)).child(pill_button(
                "library-load-more",
                i18n::translate(locale, Key::LibraryLoadMore),
                Some(IconName::ChevronDown),
                colors,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.load_more_library(cx);
                    cx.notify();
                }),
            )))
        })
        .into_any_element()
}

fn render_favorite_row(
    favorite: &FavoriteEntry,
    index: usize,
    colors: &SidebarPalette,
    locale: Locale,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let uri = favorite.uri.clone();
    let title = if favorite.title.trim().is_empty() {
        favorite.source().display_name()
    } else {
        favorite.title.clone()
    };
    let source = favorite.source();
    let source_enqueue = source.clone();
    div()
        .id(("favorite-row", index))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(6.))
        .rounded_md()
        .hover(move |s| s.bg(colors.hover))
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(13.))
                .text_color(colors.accent)
                .child(media_kind_icon(favorite.media_kind)),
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
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.fg)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(colors.muted_fg)
                        .child(media_kind_label(locale, favorite.media_kind)),
                ),
        )
        .child(
            small_action(
                ("favorite-play", index),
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
            small_action(
                ("favorite-enqueue", index),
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
            small_action(
                ("favorite-remove", index),
                IconName::HeartOff,
                colors.subtle,
                colors.accent,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                cx.stop_propagation();
                let events = this.controller.remove_favorite(&uri);
                this.apply_and_show(events, cx);
            })),
        )
        .into_any_element()
}

fn render_favorites_tab(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let favorites = view.favorites.clone();
    let query = view.favorites_filter.read(cx).value().trim().to_lowercase();

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .pb(px(8.))
        .child(pill_button(
            "favorites-play-all",
            i18n::translate(locale, Key::PlayAll),
            Some(IconName::Play),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let sources = favorite_play_all_sources(&this.favorites);
                if sources.is_empty() {
                    return;
                }
                let events = this.controller.load_playlist_and_play(sources, 0);
                this.apply_and_show(events, cx);
            }),
        ));
    let filter = div()
        .px(px(12.))
        .pb(px(8.))
        .child(Input::new(&view.favorites_filter).small().cleanable(true));

    let content: AnyElement = if favorites.is_empty() {
        if query.is_empty() {
            empty_state(
                i18n::translate(locale, Key::FavoritesEmpty),
                i18n::translate(locale, Key::FavoritesEmptyHint),
                colors,
            )
        } else {
            empty_state(
                i18n::translate(locale, Key::FavoritesNoMatches),
                i18n::translate(locale, Key::FavoritesNoMatchesHint),
                colors,
            )
        }
    } else {
        let rows = favorites
            .iter()
            .enumerate()
            .map(|(index, favorite)| render_favorite_row(favorite, index, colors, locale, cx))
            .collect::<Vec<_>>();
        div()
            .id("favorites-scroll")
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
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .child(filter)
        .child(content)
        .into_any_element()
}

/// Render the right-hand sidebar drawer.
pub fn render_sidebar(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let colors = palette(view, cx);
    let tab = view.sidebar_tab;
    let locale = view.locale;

    let tabs = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.))
        // --- Subtitle Study Tools ---
        .flex_wrap()
        .child(tab_button(
            "sidebar-tab-playlist",
            i18n::translate(locale, Key::Playlist),
            IconName::ListVideo,
            tab == SidebarTab::Playlist,
            &colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::Playlist, window, cx);
            }),
        ))
        .child(tab_button(
            "sidebar-tab-library",
            i18n::translate(locale, Key::Library),
            IconName::Library,
            tab == SidebarTab::Library,
            &colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::Library, window, cx);
            }),
        ))
        .child(tab_button(
            "sidebar-tab-favorites",
            i18n::translate(locale, Key::Favorites),
            IconName::Heart,
            tab == SidebarTab::Favorites,
            &colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::Favorites, window, cx);
            }),
        ))
        .child(tab_button(
            "sidebar-tab-saved",
            i18n::translate(locale, Key::Saved),
            IconName::Star,
            tab == SidebarTab::Saved,
            &colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::Saved, window, cx);
            }),
        ))
        .child(tab_button(
            "sidebar-tab-history",
            i18n::translate(locale, Key::History),
            IconName::Clock,
            tab == SidebarTab::History,
            &colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::History, window, cx);
            }),
        ))
        // --- Subtitle Study Tools ---
        .child(tab_button(
            "sidebar-tab-transcript",
            i18n::translate(locale, Key::Transcript),
            IconName::FileText,
            tab == SidebarTab::Transcript,
            &colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::Transcript, window, cx);
            }),
        ));

    let close = small_action(
        "sidebar-close",
        IconName::Close,
        colors.subtle,
        colors.muted_fg,
    )
    .on_click(cx.listener(|this, _, window, cx| {
        cx.stop_propagation();
        this.toggle_sidebar(window, cx);
    }));

    let body = match tab {
        SidebarTab::Playlist => render_playlist_tab(view, &colors, cx),
        SidebarTab::Library => render_library_tab(view, &colors, cx),
        SidebarTab::Favorites => render_favorites_tab(view, &colors, cx),
        SidebarTab::Saved => render_saved_tab(view, &colors, cx),
        SidebarTab::History => render_history_tab(view, &colors, cx),
        // --- Subtitle Study Tools ---
        SidebarTab::Transcript => crate::transcript_panel::render_transcript_tab(view, cx),
    };

    div()
        .w(sidebar_width())
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(colors.bg)
        .text_color(colors.fg)
        .border_l_1()
        .border_color(colors.border)
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(8.))
                .pt(px(10.))
                .pb(px(8.))
                .child(tabs)
                .child(close),
        )
        .child(body)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn favorite(uri: &str, title: &str) -> FavoriteEntry {
        FavoriteEntry {
            uri: uri.to_string(),
            title: title.to_string(),
            media_kind: MediaKind::Audio,
            added_at: 0,
        }
    }

    #[test]
    fn sort_pills_toggle_active_name_and_duration_directions() {
        assert_eq!(
            next_library_sort(LibrarySortBy::TitleAsc, LibrarySortBy::TitleAsc),
            LibrarySortBy::TitleDesc
        );
        assert_eq!(
            next_library_sort(LibrarySortBy::TitleDesc, LibrarySortBy::TitleAsc),
            LibrarySortBy::TitleAsc
        );
        assert_eq!(
            next_library_sort(LibrarySortBy::RecentlyAdded, LibrarySortBy::TitleAsc),
            LibrarySortBy::TitleAsc
        );
        assert_eq!(
            next_library_sort(LibrarySortBy::DurationDesc, LibrarySortBy::DurationDesc),
            LibrarySortBy::DurationAsc
        );
        assert_eq!(
            next_library_sort(LibrarySortBy::DurationAsc, LibrarySortBy::DurationDesc),
            LibrarySortBy::DurationDesc
        );
        assert_eq!(
            next_library_sort(LibrarySortBy::TitleAsc, LibrarySortBy::RecentlyAdded),
            LibrarySortBy::RecentlyAdded
        );
    }

    #[test]
    fn favorite_uri_set_only_contains_stored_favorites() {
        let uris = favorite_uri_set(vec![
            favorite("file:///a.flac", "A"),
            favorite("file:///b.flac", "B"),
        ]);
        assert!(uris.contains("file:///a.flac"));
        assert!(uris.contains("file:///b.flac"));
        assert!(!uris.contains("file:///c.flac"));
        assert_eq!(uris.len(), 2);
    }

    #[test]
    fn favorite_play_all_uses_only_the_provided_filtered_entries() {
        let filtered = vec![
            favorite("file:///a.flac", "A"),
            favorite("file:///b.flac", "B"),
        ];
        let sources = favorite_play_all_sources(&filtered);
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].display_name(), "a.flac");
        assert_eq!(sources[1].display_name(), "b.flac");
    }

    #[test]
    fn favorite_heart_reflects_membership() {
        assert_eq!(favorite_heart_icon(true), IconName::Heart);
        assert_eq!(favorite_heart_icon(false), IconName::HeartOff);
    }

    #[test]
    fn resolution_badges_map_known_heights_and_skip_unknown() {
        assert_eq!(resolution_badge(Some(4320)).as_deref(), Some("8K"));
        assert_eq!(resolution_badge(Some(4319)).as_deref(), Some("4K"));
        assert_eq!(resolution_badge(Some(2160)).as_deref(), Some("4K"));
        assert_eq!(resolution_badge(Some(2159)).as_deref(), Some("2159p"));
        assert_eq!(resolution_badge(Some(1440)).as_deref(), Some("1440p"));
        assert_eq!(resolution_badge(Some(1080)).as_deref(), Some("1080p"));
        assert_eq!(resolution_badge(Some(720)).as_deref(), Some("720p"));
        assert_eq!(resolution_badge(Some(480)).as_deref(), Some("480p"));
        assert_eq!(resolution_badge(Some(0)), None);
        assert_eq!(resolution_badge(None), None);
    }

    #[test]
    fn tag_pill_summary_caps_inline_pills_and_reports_overflow() {
        let tags: Vec<String> = ["action", "scifi", "favorite", "rewatch", "hd"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let (labels, overflow) = tag_pill_summary(&tags, 3);
        assert_eq!(labels, vec!["action", "scifi", "favorite"]);
        assert_eq!(overflow, 2);

        let (labels, overflow) = tag_pill_summary(&tags[..3], 3);
        assert_eq!(labels.len(), 3);
        assert_eq!(overflow, 0);

        let (labels, overflow) = tag_pill_summary(&[], 3);
        assert!(labels.is_empty());
        assert_eq!(overflow, 0);

        let (labels, overflow) = tag_pill_summary(&tags, 0);
        assert_eq!(labels, vec!["action"]);
        assert_eq!(overflow, 4);
    }

    #[test]
    fn smart_playlist_labels_are_localized_for_all_kinds() {
        for kind in SmartPlaylistKind::ALL {
            let en = smart_playlist_label(Locale::En, kind);
            let zh = smart_playlist_label(Locale::ZhCn, kind);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{kind:?} should be localized");
        }
    }

    #[test]
    fn custom_smart_playlist_filter_labels_are_localized() {
        for kind in lumina_core::SmartPlaylistMediaKind::ALL {
            let en = i18n::smart_playlist_media_label(Locale::En, kind);
            let zh = i18n::smart_playlist_media_label(Locale::ZhCn, kind);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh);
        }
        for watched in lumina_core::SmartPlaylistWatched::ALL {
            let en = i18n::smart_playlist_watched_label(Locale::En, watched);
            let zh = i18n::smart_playlist_watched_label(Locale::ZhCn, watched);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh);
        }
        for resume in lumina_core::SmartPlaylistResume::ALL {
            let en = i18n::smart_playlist_resume_label(Locale::En, resume);
            let zh = i18n::smart_playlist_resume_label(Locale::ZhCn, resume);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh);
        }
        for sort in lumina_core::SmartPlaylistSort::ALL {
            let en = i18n::smart_playlist_sort_label(Locale::En, sort);
            let zh = i18n::smart_playlist_sort_label(Locale::ZhCn, sort);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh);
        }
        for scope in lumina_core::SmartPlaylistFolderScope::ALL {
            let en = i18n::smart_playlist_folder_scope_label(Locale::En, scope);
            let zh = i18n::smart_playlist_folder_scope_label(Locale::ZhCn, scope);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh);
        }
        for key in [
            Key::SmartPlaylistNew,
            Key::SmartPlaylistEditTitle,
            Key::SmartPlaylistNamePlaceholder,
            Key::SmartPlaylistQueryLabel,
            Key::SmartPlaylistExcludedTagsLabel,
            Key::SmartPlaylistExcludedTagsPlaceholder,
            Key::SmartPlaylistTagMatchLabel,
            Key::SmartPlaylistTagMatchAll,
            Key::SmartPlaylistTagMatchAny,
            Key::SmartPlaylistFolderScopeLabel,
            Key::SmartPlaylistFolderScopeHint,
            Key::SmartPlaylistFolderAny,
            Key::SmartPlaylistFolderAll,
            Key::SmartPlaylistFoldersClear,
            Key::SmartPlaylistFolderMissingHint,
        ] {
            let en = i18n::translate(Locale::En, key);
            let zh = i18n::translate(Locale::ZhCn, key);
            assert!(!en.trim().is_empty());
            assert!(!zh.trim().is_empty());
            assert_ne!(en, zh, "{key:?}");
        }
    }
}
