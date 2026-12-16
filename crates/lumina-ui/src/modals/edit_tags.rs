use super::*;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use lumina_core::{
    AudioArtwork, AudioMetadata, AudioTagEdit, CoreError, MediaSource, cache_audio_artwork,
    extract_audio_metadata, write_audio_metadata,
};

use crate::audio_view::decode_artwork;
use crate::visualizer_view;

static EDIT_TAGS_LOAD_TOKEN: AtomicU64 = AtomicU64::new(0);

fn next_edit_tags_token() -> u64 {
    EDIT_TAGS_LOAD_TOKEN
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditTagsSubmitBlock {
    LoadingMetadata,
    MetadataLoadFailed,
}

pub(crate) fn edit_tags_controls_enabled(state: &EditTagsLoadState) -> bool {
    matches!(state, EditTagsLoadState::Ready)
}

fn initial_edit_tags_load_state(prefilled: bool) -> EditTagsLoadState {
    if prefilled {
        EditTagsLoadState::Ready
    } else {
        EditTagsLoadState::Loading
    }
}

pub(crate) fn check_edit_tags_submission(
    state: &EditTagsLoadState,
) -> Result<(), EditTagsSubmitBlock> {
    match state {
        EditTagsLoadState::Ready => Ok(()),
        EditTagsLoadState::Loading => Err(EditTagsSubmitBlock::LoadingMetadata),
        EditTagsLoadState::Failed(_) => Err(EditTagsSubmitBlock::MetadataLoadFailed),
    }
}

fn edit_tags_load_response_is_current(active_token: u64, request_token: u64) -> bool {
    active_token == request_token
}

fn edit_tags_status_message(locale: Locale, state: &EditTagsLoadState) -> Option<String> {
    match state {
        EditTagsLoadState::Loading => {
            Some(i18n::translate(locale, Key::EditTagsLoadingMetadata).to_string())
        }
        EditTagsLoadState::Failed(error) => Some(locale.fmt(Key::EditTagsLoadFailed, &[error])),
        EditTagsLoadState::Ready => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EditTagsCoverRequest {
    path: PathBuf,
    load_token: u64,
    cover_token: u64,
}

impl EditTagsCoverRequest {
    fn is_current(&self, path: &Path, load_token: u64, cover_token: u64) -> bool {
        self.path == path && self.load_token == load_token && self.cover_token == cover_token
    }
}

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

fn input_field(label: &str, input: &Entity<InputState>, enabled: bool) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(field_label(label))
        .child(
            Input::new(input)
                .w_full()
                .cleanable(enabled)
                .disabled(!enabled),
        )
        .into_any_element()
}

pub(crate) fn render_edit_tags(
    view: &PlayerView,
    modal: &EditTagsModal,
    cx: &mut Context<PlayerView>,
) -> AnyElement {
    let locale = view.locale;
    let palette = palette(cx, &view.controller.config().appearance);
    let controls_enabled = edit_tags_controls_enabled(&modal.load_state);
    let status_message = edit_tags_status_message(locale, &modal.load_state);
    let status_color = match &modal.load_state {
        EditTagsLoadState::Failed(_) => DANGER,
        _ => TEXT_MUTED,
    };
    let cover_status = if modal.artwork_changed {
        let name = modal.cover_name.clone().unwrap_or_default();
        locale.fmt(Key::CoverSelected, &[&name])
    } else if modal.existing_artwork {
        i18n::translate(locale, Key::CoverEmbedded).to_string()
    } else {
        i18n::translate(locale, Key::CoverNone).to_string()
    };
    let choose_cover_button = if controls_enabled {
        modal_button(
            "edit-tags-choose-cover",
            i18n::translate(locale, Key::ChooseCover),
            false,
            palette,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.choose_edit_tags_cover(window, cx);
        }))
    } else {
        modal_button(
            "edit-tags-choose-cover",
            i18n::translate(locale, Key::ChooseCover),
            false,
            palette,
        )
        .opacity(0.5)
    };
    let save_button = if controls_enabled {
        modal_button(
            "edit-tags-save",
            i18n::translate(locale, Key::Save),
            true,
            palette,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            cx.stop_propagation();
            this.submit_edit_tags(window, cx);
        }))
    } else {
        modal_button(
            "edit-tags-save",
            i18n::translate(locale, Key::Save),
            true,
            palette,
        )
        .opacity(0.5)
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
        .when_some(status_message, |el, message| {
            el.child(
                div()
                    .id("edit-tags-status")
                    .py(px(2.))
                    .text_size(px(11.5))
                    .text_color(status_color)
                    .child(message),
            )
        })
        .child(input_field(
            i18n::translate(locale, Key::TagTitle),
            &modal.title_input,
            controls_enabled,
        ))
        .child(input_field(
            i18n::translate(locale, Key::TagArtist),
            &modal.artist_input,
            controls_enabled,
        ))
        .child(input_field(
            i18n::translate(locale, Key::TagAlbum),
            &modal.album_input,
            controls_enabled,
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(10.))
                .child(div().w(px(140.)).child(input_field(
                    i18n::translate(locale, Key::TagYear),
                    &modal.year_input,
                    controls_enabled,
                )))
                .child(div().w(px(140.)).child(input_field(
                    i18n::translate(locale, Key::TagTrackNumber),
                    &modal.track_input,
                    controls_enabled,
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
                        .child(choose_cover_button),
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
        .child(save_button)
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
        let load_token = next_edit_tags_token();
        let prefilled = prefill.is_some();
        let load_metadata = !prefilled;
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
                    InputEvent::PressEnter { .. } => {
                        let ready = matches!(
                            this.modal.as_ref(),
                            Some(Modal::EditAudioTags(modal))
                                if edit_tags_controls_enabled(&modal.load_state)
                        );
                        if ready {
                            this.submit_edit_tags(window, cx);
                        }
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ));
        }
        self.open_menu = None;
        self.context_menu = None;
        let existing_artwork = metadata.artwork.is_some();
        let load_state = initial_edit_tags_load_state(prefilled);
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
            cover_token: 0,
            load_state,
            _subscriptions: subscriptions,
        })));
        if prefilled {
            title_input.update(cx, |state, cx| state.focus(window, cx));
        } else {
            window.focus(&self.modal_focus_handle, cx);
        }
        if load_metadata {
            let load_path = path;
            cx.spawn_in(window, async move |this, cx| {
                let loaded = cx
                    .background_executor()
                    .spawn(async move {
                        extract_audio_metadata(&load_path).map_err(|err| err.to_string())
                    })
                    .await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let ready_title_input = {
                        let Some(Modal::EditAudioTags(modal)) = &mut this.modal else {
                            return;
                        };
                        if !edit_tags_load_response_is_current(modal.load_token, load_token) {
                            return;
                        }
                        match loaded {
                            Ok(metadata) => {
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
                                modal.load_state = EditTagsLoadState::Ready;
                                Some(modal.title_input.clone())
                            }
                            Err(error) => {
                                modal.load_state = EditTagsLoadState::Failed(error);
                                None
                            }
                        }
                    };
                    if let Some(title_input) = ready_title_input {
                        title_input.update(cx, |state, cx| state.focus(window, cx));
                    } else {
                        window.focus(&this.modal_focus_handle, cx);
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
        let prefill = self
            .audio_metadata
            .as_ref()
            .filter(|_| self.audio_path.as_ref() == Some(&path))
            .cloned();
        self.open_edit_tags_modal(path, prefill, window, cx);
    }

    pub(crate) fn choose_edit_tags_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::EditAudioTags(modal)) = self.modal.as_ref() else {
            return;
        };
        if !edit_tags_controls_enabled(&modal.load_state) {
            return;
        }
        let request = EditTagsCoverRequest {
            path: modal.path.clone(),
            load_token: modal.load_token,
            cover_token: next_edit_tags_token(),
        };
        if let Some(Modal::EditAudioTags(modal)) = &mut self.modal {
            modal.cover_token = request.cover_token;
        }
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = lumina_platform::dialog::pick_cover_image(&labels).await else {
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
            let _ = this.update_in(cx, |this, _window, cx| {
                let is_current = match this.modal.as_ref() {
                    Some(Modal::EditAudioTags(modal)) => {
                        request.is_current(&modal.path, modal.load_token, modal.cover_token)
                    }
                    _ => false,
                };
                if !is_current {
                    return;
                }
                match loaded {
                    Some((data, mime)) => {
                        if let Some(Modal::EditAudioTags(modal)) = &mut this.modal {
                            modal.artwork = Some(AudioArtwork { data, mime });
                            modal.artwork_changed = true;
                            modal.cover_name = Some(name);
                        }
                        cx.notify();
                    }
                    None => {
                        this.osd.show(
                            i18n::translate(this.locale, Key::CoverLoadFailed),
                            Instant::now(),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn submit_edit_tags(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::EditAudioTags(modal)) = self.modal.as_ref() else {
            return;
        };
        if check_edit_tags_submission(&modal.load_state).is_err() {
            cx.notify();
            return;
        }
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
            video_width: None,
            video_height: None,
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

    #[test]
    fn pending_metadata_load_disables_controls_and_shows_localized_loading() {
        let state = EditTagsLoadState::Loading;
        assert!(!edit_tags_controls_enabled(&state));
        assert_eq!(
            check_edit_tags_submission(&state),
            Err(EditTagsSubmitBlock::LoadingMetadata)
        );
        let en = edit_tags_status_message(Locale::En, &state).unwrap();
        let zh = edit_tags_status_message(Locale::ZhCn, &state).unwrap();
        assert_eq!(en, "Loading audio tags…");
        assert_eq!(zh, "正在加载音频标签…");
        assert!(edit_tags_load_response_is_current(11, 11));
        assert!(!edit_tags_load_response_is_current(12, 11));
    }

    #[test]
    fn failed_metadata_load_shows_localized_error_and_stays_blocked() {
        let state = EditTagsLoadState::Failed("invalid container".to_string());
        assert!(!edit_tags_controls_enabled(&state));
        assert_eq!(
            check_edit_tags_submission(&state),
            Err(EditTagsSubmitBlock::MetadataLoadFailed)
        );
        assert_eq!(
            edit_tags_status_message(Locale::En, &state).as_deref(),
            Some("Failed to load audio tags: invalid container")
        );
        let zh = edit_tags_status_message(Locale::ZhCn, &state).unwrap();
        assert!(zh.contains("加载音频标签失败"), "{zh}");
        assert!(zh.contains("invalid container"), "{zh}");
    }

    #[test]
    fn ready_metadata_enables_controls_and_submission() {
        let state = EditTagsLoadState::Ready;
        assert!(edit_tags_controls_enabled(&state));
        assert_eq!(check_edit_tags_submission(&state), Ok(()));
        assert_eq!(edit_tags_status_message(Locale::En, &state), None);
        assert!(edit_tags_load_response_is_current(12, 12));
    }

    #[test]
    fn prefilled_open_is_immediately_ready_while_unprefilled_starts_loading() {
        assert_eq!(initial_edit_tags_load_state(true), EditTagsLoadState::Ready);
        assert_eq!(
            initial_edit_tags_load_state(false),
            EditTagsLoadState::Loading
        );
    }

    #[test]
    fn stale_cover_response_cannot_update_reopened_same_path_modal() {
        let path = PathBuf::from("/music/a.flac");
        let request = EditTagsCoverRequest {
            path: path.clone(),
            load_token: 4,
            cover_token: 9,
        };
        assert!(request.is_current(&path, 4, 9));
        assert!(!request.is_current(&path, 5, 9));
        assert!(!request.is_current(&path, 4, 10));
        let other_path = PathBuf::from("/music/b.flac");
        assert!(!request.is_current(&other_path, 4, 9));
        // A later modal reopened for the same path gets fresh load/cover tokens.
        let reopened = EditTagsCoverRequest {
            path: path.clone(),
            load_token: 5,
            cover_token: 10,
        };
        assert!(!request.is_current(&reopened.path, reopened.load_token, reopened.cover_token));
    }

    #[test]
    fn early_enter_or_save_submission_is_blocked_until_ready() {
        let path = PathBuf::from("/music/a.flac");
        let pending = EditTagsLoadState::Loading;
        assert_eq!(
            check_edit_tags_submission(&pending),
            Err(EditTagsSubmitBlock::LoadingMetadata)
        );
        let failed = EditTagsLoadState::Failed("permission denied".to_string());
        assert_eq!(
            check_edit_tags_submission(&failed),
            Err(EditTagsSubmitBlock::MetadataLoadFailed)
        );
        let ready = EditTagsLoadState::Ready;
        assert_eq!(check_edit_tags_submission(&ready), Ok(()));
        // Stale result from the first pending modal is rejected for the reopened path.
        let first_token = 21;
        let reopened_token = 22;
        assert!(!edit_tags_load_response_is_current(
            reopened_token,
            first_token
        ));
        let request = EditTagsCoverRequest {
            path,
            load_token: first_token,
            cover_token: 1,
        };
        assert!(!request.is_current(&request.path, reopened_token, 2));
    }
}
