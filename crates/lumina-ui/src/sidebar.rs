//! Collapsible right drawer with Playlist and History/Resume tabs.
//!
//! Colours come from the gpui-component theme so the drawer follows the
//! system light/dark appearance while the video HUD stays dark.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, Hsla, IntoElement, ParentElement, Pixels,
    Render, StatefulInteractiveElement, Styled, Window, div, px, relative,
};
use gpui_component::input::Input;
use gpui_component::{ActiveTheme, Sizable};
use gpui_kit_assets::IconName;
use lumina_core::{HistoryEntry, PlaylistItem, PlaylistRecord, RepeatMode, format_duration};

use crate::modals::PlaylistNamePurpose;
use crate::player::PlayerView;

#[derive(Clone)]
struct DraggedQueueItem {
    index: usize,
    title: String,
}

struct DragGhost {
    title: String,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(6.))
            .rounded_md()
            .bg(gpui::hsla(0.65, 0.14, 0.08, 0.96))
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
    px(318.)
}

/// Active tab in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Playlist,
    Saved,
    History,
}

struct SidebarPalette {
    bg: Hsla,
    fg: Hsla,
    border: Hsla,
    accent: Hsla,
    accent_fg: Hsla,
    muted_fg: Hsla,
    hover: Hsla,
    subtle: Hsla,
}

fn palette(cx: &Context<PlayerView>) -> SidebarPalette {
    let theme = cx.theme();
    let colors = &theme.colors;
    SidebarPalette {
        bg: colors.sidebar,
        fg: colors.sidebar_foreground,
        border: colors.sidebar_border,
        accent: colors.sidebar_accent,
        accent_fg: colors.sidebar_accent_foreground,
        muted_fg: colors.muted_foreground,
        hover: colors.list_hover,
        subtle: colors.muted,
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
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .rounded_md()
        .cursor_pointer()
        .text_size(px(12.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { colors.accent_fg } else { colors.fg })
        .when(active, |el| el.bg(colors.accent))
        .when(!active, |el| el.hover(move |s| s.bg(colors.hover)))
        .child(div().text_size(px(14.)).child(icon))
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
    label: &'static str,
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
        .child(label)
        .on_click(on_click)
}

fn empty_state(title: &'static str, hint: &'static str, colors: &SidebarPalette) -> AnyElement {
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
                .child(title),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(colors.muted_fg)
                .child(hint),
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

    let repeat_label = match repeat {
        RepeatMode::Off => "Repeat Off",
        RepeatMode::RepeatAll => "Repeat All",
        RepeatMode::RepeatOne => "Repeat One",
        RepeatMode::Shuffle => "Shuffle",
    };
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
            "Open File",
            Some(IconName::FolderOpen),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_file_dialog(cx);
            }),
        ))
        .child(pill_button(
            "playlist-open-folder",
            "Open Folder",
            Some(IconName::Folder),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_folder_dialog(cx);
            }),
        ))
        .child(pill_button(
            "playlist-open-url",
            "Open URL",
            Some(IconName::Link),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_url_modal(window, cx);
            }),
        ))
        .child(pill_button(
            "playlist-save",
            "Save Playlist",
            Some(IconName::Save),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_playlist_name_modal(PlaylistNamePurpose::SaveQueue, None, window, cx);
            }),
        ))
        .child(pill_button(
            "playlist-import",
            "Import M3U",
            Some(IconName::Upload),
            colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.import_m3u_dialog(cx);
            }),
        ))
        .child(pill_button(
            "playlist-export",
            "Export M3U",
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
            "Clear",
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
            "Playlist is empty",
            "Open a file or folder, or drop media anywhere in the window.",
            colors,
        )
    } else if filtered.is_empty() {
        empty_state(
            "No matching items",
            "Clear the filter to see the full queue.",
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
                                |drag: &DraggedQueueItem, _offset, _window, cx| {
                                    cx.new(|_| DragGhost {
                                        title: drag.title.clone(),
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
        .child(content)
        .into_any_element()
}

fn render_saved_tab(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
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
            "New Playlist",
            Some(IconName::Plus),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_playlist_name_modal(PlaylistNamePurpose::Create, None, window, cx);
            }),
        ))
        .child(pill_button(
            "saved-save-queue",
            "Save Queue",
            Some(IconName::Save),
            colors,
            cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_playlist_name_modal(PlaylistNamePurpose::SaveQueue, None, window, cx);
            }),
        ));

    let content: AnyElement = if playlists.is_empty() {
        empty_state(
            "No saved playlists",
            "Save the current queue as a named playlist or create a new one.",
            colors,
        )
    } else {
        let rows = playlists.into_iter().map(|playlist| {
            let id = playlist.id;
            let expanded = view.expanded_playlist == Some(id);
            let name = playlist.name.clone();
            let rename_name = name.clone();
            let count = format!(
                "{} item{}",
                playlist.item_count,
                if playlist.item_count == 1 { "" } else { "s" }
            );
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
                        .child("Empty playlist")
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
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.))
                                .px(px(4.))
                                .py(px(2.))
                                .rounded_md()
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
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
                                            cx.stop_propagation();
                                            let events = this
                                                .controller
                                                .remove_saved_playlist_item(id, position);
                                            this.apply_and_show(events, cx);
                                        },
                                    )),
                                )
                                .into_any_element()
                        }))
                        .into_any_element()
                };
                column = column.child(preview_rows);
            }
            column.into_any_element()
        });

        div()
            .id("saved-scroll")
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
        .child(content)
        .into_any_element()
}

fn render_history_tab(
    view: &PlayerView,
    colors: &SidebarPalette,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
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
                    format!("{total} recent items")
                } else {
                    format!("{} of {total} recent items", filtered.len())
                },
            ));
    if total > 0 {
        header = header.child(pill_button(
            "history-clear",
            "Clear",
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
            "No playback history yet",
            "Media you play shows up here with its resume position.",
            colors,
        )
    } else if filtered.is_empty() {
        empty_state(
            "No matching history",
            "Clear the search to see all recent items.",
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
            let plays = format!(
                "{} play{}",
                entry.play_count,
                if entry.play_count == 1 { "" } else { "s" }
            );
            let detail = if entry.duration_secs > 0.0 {
                format!(
                    "{}% · {} / {} · {plays}",
                    (progress * 100.0).round() as u32,
                    format_duration(entry.position_secs),
                    format_duration(entry.duration_secs),
                )
            } else {
                format!("{} · {plays}", format_duration(entry.position_secs))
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

/// Render the right-hand sidebar drawer.
pub fn render_sidebar(view: &PlayerView, cx: &mut Context<PlayerView>) -> AnyElement {
    let colors = palette(cx);
    let tab = view.sidebar_tab;

    let tabs = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .child(tab_button(
            "sidebar-tab-playlist",
            "Playlist",
            IconName::ListVideo,
            tab == SidebarTab::Playlist,
            &colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::Playlist, cx);
            }),
        ))
        .child(tab_button(
            "sidebar-tab-saved",
            "Saved",
            IconName::Star,
            tab == SidebarTab::Saved,
            &colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::Saved, cx);
            }),
        ))
        .child(tab_button(
            "sidebar-tab-history",
            "History",
            IconName::Clock,
            tab == SidebarTab::History,
            &colors,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.set_sidebar_tab(SidebarTab::History, cx);
            }),
        ));

    let close = small_action(
        "sidebar-close",
        IconName::Close,
        colors.subtle,
        colors.muted_fg,
    )
    .on_click(cx.listener(|this, _, _, cx| {
        cx.stop_propagation();
        this.toggle_sidebar(cx);
    }));

    let body = match tab {
        SidebarTab::Playlist => render_playlist_tab(view, &colors, cx),
        SidebarTab::Saved => render_saved_tab(view, &colors, cx),
        SidebarTab::History => render_history_tab(view, &colors, cx),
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
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(10.))
                .pt(px(10.))
                .pb(px(8.))
                .child(tabs)
                .child(close),
        )
        .child(body)
        .into_any_element()
}
