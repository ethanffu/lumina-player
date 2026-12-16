use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use lumina_core::{
    AudioArtwork, AudioMetadata, AudioTagEdit, CoreError, MediaSource, cache_audio_artwork,
    extract_audio_metadata, write_audio_metadata,
};

use crate::audio_view::decode_artwork;
use crate::visualizer_view;

static EDIT_TAGS_LOAD_TOKEN: AtomicU64 = AtomicU64::new(0);

fn old_modified_at_for(library_items: &[lumina_core::LibraryItem], uri: &str) -> Option<i64> {
    library_items
        .iter()
        .find(|item| item.uri == uri)
        .and_then(|item| item.modified_at)
}

fn apply_cached_tag_metadata(
    library_items: &mut [lumina_core::LibraryItem],
    uri: &str,
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
) {
    for item in library_items.iter_mut().filter(|item| item.uri == uri) {
        item.title = title.to_string();
        item.artist = artist.map(str::to_string);
        item.album = album.map(str::to_string);
    }
}

fn field_label(label: &str) -> AnyElement {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(TEXT_MUTED)
        .child(label.to_string())
        .into_any_element()
}

fn input_field(label: &str, input: &Entity<InputState>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(field_label(label))
        .child(Input::new(input).w_full().cleanable(true))
        .into_any_element()
}

pub(crate) fn render_edit_tags(
    view: &PlayerView,
    modal: &EditTagsModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let cover_status = if modal.artwork_changed {
        let name = modal.cover_name.clone().unwrap_or_default();
        locale.fmt(Key::CoverSelected, &[&name])
    } else if modal.existing_artwork {
        i18n::translate(locale, Key::CoverEmbedded).to_string()
    } else {
        i18n::translate(locale, Key::CoverNone).to_string()
    };

    let body = div()
        .id("edit-tags-scroll")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(18.))
        .pb(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(input_field(
            i18n::translate(locale, Key::TagTitle),
            &modal.title_input,
        ))
        .child(input_field(
            i18n::translate(locale, Key::TagArtist),
            &modal.artist_input,
        ))
        .child(input_field(
            i18n::translate(locale, Key::TagAlbum),
            &modal.album_input,
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(10.))
                .child(div().w(px(140.)).child(input_field(
                    i18n::translate(locale, Key::TagYear),
                    &modal.year_input,
                )))
                .child(div().w(px(140.)).child(input_field(
                    i18n::translate(locale, Key::TagTrackNumber),
                    &modal.track_input,
                ))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .pt(px(2.))
                .child(field_label(i18n::translate(locale, Key::TagCover)))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_size(px(11.5))
                                .text_color(TEXT)
                                .child(cover_status),
                        )
                        .child(
                            modal_button(
                                "edit-tags-choose-cover",
                                i18n::translate(locale, Key::ChooseCover),
                                false,
                                palette,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.choose_edit_tags_cover(window, cx);
                                },
                            )),
                        ),
                ),
        )
        .into_any_element();

    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(div().ml_auto())
        .child(
            modal_button(
                "edit-tags-cancel",
                i18n::translate(locale, Key::Cancel),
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
                "edit-tags-save",
                i18n::translate(locale, Key::Save),
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.submit_edit_tags(window, cx);
            })),
        )
        .into_any_element();

    modal_shell(
        i18n::translate(locale, Key::EditTagsTitle),
        Some(i18n::translate(locale, Key::EditTagsSubtitle)),
        520.0,
        None,
        body,
        footer,
        palette,
    )
}

impl PlayerView {
    /// Open the tag editor for a local audio file, pre-filling fields from
    /// `prefill` when supplied or by reading the file tags.
    pub(crate) fn open_edit_tags_modal(
        &mut self,
        path: PathBuf,
        prefill: Option<AudioMetadata>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.locale;
        let uri = MediaSource::LocalPath(path.clone()).storage_uri();
        let load_token = EDIT_TAGS_LOAD_TOKEN
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let load_metadata = prefill.is_none();
        let metadata = prefill.unwrap_or_default();
        let title_value = metadata.title.clone().unwrap_or_default();
        let artist_value = metadata.artist.clone().unwrap_or_default();
        let album_value = metadata.album.clone().unwrap_or_default();
        let year_value = metadata
            .year
            .map(|year| year.to_string())
            .unwrap_or_default();
        let track_value = metadata
            .track_number
            .map(|track| track.to_string())
            .unwrap_or_default();

        let title_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::TagTitle))
                .default_value(title_value)
        });
        let artist_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::TagArtist))
                .default_value(artist_value)
        });
        let album_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(locale, Key::TagAlbum))
                .default_value(album_value)
        });
        let year_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("2026")
                .default_value(year_value)
        });
        let track_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("1")
                .default_value(track_value)
        });
        let mut subscriptions = Vec::new();
        for input in [
            &title_input,
            &artist_input,
            &album_input,
            &year_input,
            &track_input,
        ] {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit_edit_tags(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ));
        }
        self.open_menu = None;
        self.context_menu = None;
        let existing_artwork = metadata.artwork.is_some();
        self.modal = Some(Modal::EditAudioTags(Box::new(EditTagsModal {
            path: path.clone(),
            uri: uri.clone(),
            title_input: title_input.clone(),
            artist_input,
            album_input,
            year_input,
            track_input,
            artwork: metadata.artwork,
            existing_artwork,
            artwork_changed: false,
            cover_name: None,
            load_token,
            _subscriptions: subscriptions,
        })));
        title_input.update(cx, |state, cx| state.focus(window, cx));
        if load_metadata {
            let load_path = path;
            cx.spawn_in(window, async move |this, cx| {
                let loaded = cx
                    .background_executor()
                    .spawn(async move { extract_audio_metadata(&load_path).ok() })
                    .await;
                let Some(metadata) = loaded else {
                    return;
                };
                let title_value = metadata.title.clone().unwrap_or_default();
                let artist_value = metadata.artist.clone().unwrap_or_default();
                let album_value = metadata.album.clone().unwrap_or_default();
                let year_value = metadata
                    .year
                    .map(|year| year.to_string())
                    .unwrap_or_default();
                let track_value = metadata
                    .track_number
                    .map(|track| track.to_string())
                    .unwrap_or_default();
                let _ = this.update_in(cx, |this, window, cx| {
                    let Some(Modal::EditAudioTags(modal)) = &mut this.modal else {
                        return;
                    };
                    if modal.load_token != load_token {
                        return;
                    }
                    modal.title_input.update(cx, |state, cx| {
                        state.set_value(title_value, window, cx);
                    });
                    modal.artist_input.update(cx, |state, cx| {
                        state.set_value(artist_value, window, cx);
                    });
                    modal.album_input.update(cx, |state, cx| {
                        state.set_value(album_value, window, cx);
                    });
                    modal.year_input.update(cx, |state, cx| {
                        state.set_value(year_value, window, cx);
                    });
                    modal.track_input.update(cx, |state, cx| {
                        state.set_value(track_value, window, cx);
                    });
                    if !modal.artwork_changed {
                        modal.artwork = metadata.artwork;
                        modal.existing_artwork = modal.artwork.is_some();
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Open the tag editor for the local file currently in the audio view.
    pub(crate) fn open_edit_tags_for_current(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self
            .controller
            .snapshot()
            .source
            .as_ref()
            .and_then(|source| source.local_path().map(|path| path.to_path_buf()));
        let Some(path) = path else {
            return;
        };
        let prefill = self.audio_metadata.clone();
        self.open_edit_tags_modal(path, prefill, window, cx);
    }

    pub(crate) fn choose_edit_tags_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = lumina_platform::dialog::pick_cover_image().await else {
                return;
            };
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let data = std::fs::read(&path).ok()?;
                    if data.is_empty() {
                        return None;
                    }
                    let format = image::guess_format(&data).ok()?;
                    Some((data, Some(format.to_mime_type().to_string())))
                })
                .await;
            let _ = this.update_in(cx, |this, _window, cx| match loaded {
                Some((data, mime)) => {
                    if let Some(Modal::EditAudioTags(modal)) = &mut this.modal {
                        modal.artwork = Some(AudioArtwork { data, mime });
                        modal.artwork_changed = true;
                        modal.cover_name = Some(name);
                    }
                    cx.notify();
                }
                _ => {
                    this.osd.show(
                        i18n::translate(this.locale, Key::CoverLoadFailed),
                        Instant::now(),
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn submit_edit_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::EditAudioTags(modal)) = self.modal.as_ref() else {
            return;
        };
        let parse_number = |raw: String| -> Result<Option<u32>, ()> {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            match trimmed.parse::<u32>() {
                Ok(0) => Ok(None),
                Ok(value) => Ok(Some(value)),
                Err(_) => Err(()),
            }
        };
        let year = match parse_number(modal.year_input.read(cx).value().to_string()) {
            Ok(value) => value,
            Err(()) => {
                self.osd.show(
                    i18n::translate(self.locale, Key::TagInvalidNumber),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
                return;
            }
        };
        let track_number = match parse_number(modal.track_input.read(cx).value().to_string()) {
            Ok(value) => value,
            Err(()) => {
                self.osd.show(
                    i18n::translate(self.locale, Key::TagInvalidNumber),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
                return;
            }
        };
        let clean = |raw: String| {
            let trimmed = raw.trim().to_string();
            (!trimmed.is_empty()).then_some(trimmed)
        };
        let edit = AudioTagEdit {
            title: clean(modal.title_input.read(cx).value().to_string()),
            artist: clean(modal.artist_input.read(cx).value().to_string()),
            album: clean(modal.album_input.read(cx).value().to_string()),
            year,
            track_number,
            artwork: if modal.artwork_changed {
                modal.artwork.clone()
            } else {
                None
            },
        };
        let path = modal.path.clone();
        let uri = modal.uri.clone();
        let old_modified_at = old_modified_at_for(&self.library_items, &uri);

        self.close_modal(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    write_audio_metadata(&path, &edit)?;
                    let metadata = extract_audio_metadata(&path)?;
                    let modified_at = std::fs::metadata(&path)
                        .ok()
                        .and_then(|meta| meta.modified().ok())
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|duration| duration.as_millis() as i64);
                    let art_url = metadata
                        .artwork
                        .as_ref()
                        .and_then(|artwork| cache_audio_artwork(&uri, artwork).ok())
                        .and_then(|cached| crate::audio_view::cached_artwork_file_uri(&cached));
                    let decoded_artwork = metadata.artwork.as_ref().and_then(decode_artwork);
                    let backdrop = metadata
                        .artwork
                        .as_ref()
                        .and_then(visualizer_view::artwork_colors);
                    Ok::<_, CoreError>((
                        path,
                        metadata,
                        art_url,
                        modified_at,
                        decoded_artwork,
                        backdrop,
                    ))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok((
                    path,
                    metadata,
                    cached_art_url,
                    new_modified_at,
                    decoded_artwork,
                    backdrop,
                )) => {
                    let uri = MediaSource::LocalPath(path.clone()).storage_uri();
                    let title = metadata.display_title(&path);
                    let artist = metadata.artist.clone();
                    let album = metadata.album.clone();

                    let edited_path = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                    let current_path = this
                        .controller
                        .snapshot()
                        .source
                        .as_ref()
                        .and_then(MediaSource::local_path)
                        .map(|current| {
                            std::fs::canonicalize(current).unwrap_or_else(|_| current.to_path_buf())
                        });
                    if current_path.as_deref() == Some(edited_path.as_path()) {
                        this.audio_metadata_revision = this.audio_metadata_revision.wrapping_add(1);
                        if let Some(previous) = this.audio_artwork.take() {
                            let _ = window.drop_image(previous);
                        }
                        this.audio_artwork = decoded_artwork;
                        this.audio_backdrop = backdrop;
                        this.art_url = cached_art_url;
                        this.audio_metadata = Some(metadata);
                    }

                    let events = this.controller.apply_audio_tag_metadata(
                        &uri,
                        &title,
                        artist.as_deref(),
                        album.as_deref(),
                    );
                    apply_cached_tag_metadata(
                        &mut this.library_items,
                        &uri,
                        &title,
                        artist.as_deref(),
                        album.as_deref(),
                    );
                    this.library_grid.invalidate_uri(
                        window,
                        &uri,
                        &[old_modified_at, new_modified_at],
                    );
                    let ui_events = events
                        .into_iter()
                        .filter(|event| {
                            !matches!(event, lumina_core::ControllerEvent::LibraryChanged)
                        })
                        .collect::<Vec<_>>();
                    let _ = this.apply_controller_events(ui_events, cx);
                    this.osd
                        .show(i18n::translate(this.locale, Key::TagsSaved), Instant::now());
                    this.controls_visible = true;
                    this.last_mouse_activity = Instant::now();
                    cx.notify();
                }
                Err(err) => {
                    this.osd.show(
                        this.locale.fmt(Key::TagsSaveFailed, &[&err.to_string()]),
                        Instant::now(),
                    );
                    this.controls_visible = true;
                    this.last_mouse_activity = Instant::now();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::{LibraryItem, MediaKind};

    fn item(uri: &str, title: &str, modified_at: Option<i64>) -> LibraryItem {
        LibraryItem {
            id: 1,
            folder_id: 1,
            uri: uri.to_string(),
            title: title.to_string(),
            artist: None,
            album: None,
            media_kind: MediaKind::Audio,
            duration_secs: None,
            file_size: None,
            modified_at,
            scanned_at: 0,
        }
    }

    #[test]
    fn cached_library_lookup_is_used_for_old_modified_at() {
        let items = vec![
            item("file:///music/a.flac", "A", Some(10)),
            item("file:///music/b.flac", "B", Some(20)),
        ];
        assert_eq!(
            old_modified_at_for(&items, "file:///music/a.flac"),
            Some(10)
        );
        assert_eq!(old_modified_at_for(&items, "file:///music/c.flac"), None);
    }

    #[test]
    fn tag_save_updates_only_matching_cached_library_item() {
        let mut items = vec![
            item("file:///music/a.flac", "A", Some(10)),
            item("file:///music/b.flac", "B", Some(20)),
        ];
        apply_cached_tag_metadata(
            &mut items,
            "file:///music/a.flac",
            "Renamed",
            Some("Artist"),
            Some("Album"),
        );
        assert_eq!(items[0].title, "Renamed");
        assert_eq!(items[0].artist.as_deref(), Some("Artist"));
        assert_eq!(items[0].album.as_deref(), Some("Album"));
        assert_eq!(items[1].title, "B");
        assert_eq!(items[1].artist, None);
    }
}
