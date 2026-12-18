use super::*;
use gpui::ScrollStrategy;

use lumina_core::VideoMetadataUpdateOutcome;

/// Maximum probe results persisted/notified per foreground pump tick.
const VIDEO_PROBE_APPLY_BATCH: usize = 8;
/// Refill the probe queue once fewer than this many requests remain in flight.
const VIDEO_PROBE_REFILL_THRESHOLD: usize = 8;
/// Maximum newly discovered candidate videos queued per background refill.
const VIDEO_PROBE_SCAN_LIMIT: usize = 64;

/// Entering Mini Player must leave compositor fullscreen first so the saved
/// normal window bounds are restored before shrinking.
pub(crate) fn mini_player_entry_exits_fullscreen(is_fullscreen: bool) -> bool {
    is_fullscreen
}

/// Inputs to the HUD auto-hide decision. Pointer hover over any chrome element
/// or an open menu/modal/drag keeps the title bar and HUD visible, including
/// while fullscreen.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HudAutoHideState {
    pub controls_visible: bool,
    pub has_source: bool,
    pub pointer_over_chrome: bool,
    pub overlay_open: bool,
    pub dragging: bool,
    pub idle: Duration,
    pub threshold: Duration,
}

pub(crate) fn controls_should_auto_hide(state: HudAutoHideState) -> bool {
    state.controls_visible
        && state.has_source
        && !state.pointer_over_chrome
        && !state.overlay_open
        && !state.dragging
        && state.idle >= state.threshold
}

/// Size to persist on shutdown. Fullscreen never overwrites the last
/// windowed bounds; Mini Player restores its pre-mini size.
pub(crate) fn shutdown_window_size(
    is_fullscreen: bool,
    mini_mode: bool,
    pre_mini_size: Option<Size<gpui::Pixels>>,
    current_size: Size<gpui::Pixels>,
) -> Option<Size<gpui::Pixels>> {
    if is_fullscreen {
        return None;
    }
    if mini_mode {
        pre_mini_size
    } else {
        Some(current_size)
    }
}

struct AudioViewLoadResult {
    token: u64,
    key: String,
    metadata_revision: u64,
    lyrics_revision: u64,
    metadata: Option<AudioMetadata>,
    artwork_pixels: Option<crate::audio_view::DecodedArtwork>,
    backdrop: Option<lumina_core::ArtworkColors>,
    art_url: Option<String>,
    lyrics: Option<Lyrics>,
}

fn audio_load_is_current(
    current_key: Option<&str>,
    current_token: u64,
    expected_key: &str,
    expected_token: u64,
) -> bool {
    current_key == Some(expected_key) && current_token == expected_token
}

fn audio_metadata_load_is_current(current_revision: u64, load_revision: u64) -> bool {
    current_revision == load_revision
}

fn audio_lyrics_load_is_current(current_revision: u64, load_revision: u64) -> bool {
    current_revision == load_revision
}

/// Load cached synchronized or saved plain lyrics for a query-keyed
/// (stream/CUE) track. Synchronized cache entries win over plain lyrics.
fn load_query_cached_lyrics(
    cache_dir: &Path,
    plain_cache_dir: &Path,
    title: &str,
    artist: &str,
) -> Option<Lyrics> {
    lumina_core::lyrics_online::load_cached_lyrics_for_query_in(
        cache_dir,
        plain_cache_dir,
        title,
        artist,
    )
}

/// Track-relative position shown in HUD/mini-player labels, using the drag
/// preview fraction while scrubbing.
fn preview_displayed_position(snapshot: &lumina_core::PlayerSnapshot, preview: Option<f64>) -> f64 {
    match preview {
        Some(preview) => {
            let duration = snapshot.display_duration();
            if preview.is_finite() && duration.is_finite() && duration > 0.0 {
                (preview * duration).clamp(0.0, duration)
            } else {
                0.0
            }
        }
        None => snapshot.display_position(),
    }
}

/// Map a 0..=1000 seek-slider value to a track-relative seek target.
fn slider_seek_target_secs(snapshot: &lumina_core::PlayerSnapshot, value: f32) -> Option<f64> {
    let duration = snapshot.display_duration();
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    Some((value as f64 / 1000.0).clamp(0.0, 1.0) * duration)
}

/// Derive both the track-relative preview position and the absolute backend
/// position (used for video thumbnails) from a seek-bar fraction.
fn seek_hover_for_fraction(
    snapshot: &lumina_core::PlayerSnapshot,
    fraction: f32,
) -> Option<SeekHover> {
    let duration = snapshot.display_duration();
    if !duration.is_finite() || duration <= 0.0 {
        return None;
    }
    let fraction = fraction.clamp(0.0, 1.0);
    let position_secs = fraction as f64 * duration;
    let absolute_position_secs = snapshot.display_to_absolute_position(position_secs);
    Some(SeekHover {
        fraction,
        position_secs,
        absolute_position_secs,
    })
}

fn clear_unavailable_selected_tag(selected_tag: &mut Option<String>, available_tags: &[String]) {
    if selected_tag
        .as_ref()
        .is_some_and(|selected| !available_tags.iter().any(|tag| tag == selected))
    {
        *selected_tag = None;
    }
}

fn library_page_counts(total_count: usize, loaded_count: usize) -> (usize, bool) {
    let total_count = total_count.max(loaded_count);
    (total_count, total_count > loaded_count)
}

fn clear_seek_hover_state(
    seek_hover: &mut Option<SeekHover>,
    hover_thumbnail_request_key: &mut Option<(String, u64)>,
    hover_thumbnail_key: &mut Option<(String, u64)>,
) -> bool {
    let had_seek_hover = seek_hover.take().is_some();
    let had_request_key = hover_thumbnail_request_key.take().is_some();
    let had_thumbnail_key = hover_thumbnail_key.take().is_some();
    had_seek_hover || had_request_key || had_thumbnail_key
}

impl PlayerView {
    pub(super) fn video_active(&self) -> bool {
        let snapshot = self.controller.snapshot();
        if snapshot.status == PlaybackStatus::Playing && snapshot.has_video {
            return true;
        }
        // --- Audio Visuals, Tags & Groups ---
        capabilities::supports_feature(&snapshot.capabilities, BackendFeature::Visualizer)
            && crate::visualizer_view::should_animate(
                self.controller.config().appearance.visualizer_mode,
                snapshot.status,
                snapshot.has_video,
            )
            && self.audio_exchange.is_active()
    }

    /// Refresh every input placeholder after a language change.
    pub(crate) fn refresh_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.locale;
        let filters = [
            (&self.queue_filter, Key::FilterQueuePlaceholder),
            (&self.history_filter, Key::SearchHistoryPlaceholder),
            (&self.library_filter, Key::SearchLibraryPlaceholder),
            (&self.favorites_filter, Key::SearchFavoritesPlaceholder),
            // --- Subtitle Study Tools ---
            (&self.transcript_filter, Key::TranscriptSearchPlaceholder),
            (&self.library_tag_input, Key::LibraryTagPlaceholder),
        ];
        for (input, key) in filters {
            let placeholder = i18n::translate(locale, key);
            input.update(cx, |state, cx| {
                state.set_placeholder(placeholder, window, cx);
            });
        }
        if let Some(modal) = &self.modal {
            match modal {
                Modal::OpenUrl(modal) => {
                    let placeholder = i18n::translate(locale, Key::OpenUrlPlaceholder);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
                Modal::PlaylistName(modal) => {
                    let key = match modal.purpose {
                        modals::PlaylistNamePurpose::Create => Key::NewPlaylistNamePlaceholder,
                        _ => Key::PlaylistNamePlaceholder,
                    };
                    let placeholder = i18n::translate(locale, key);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
                Modal::CustomSmartPlaylist(modal) => {
                    let name_placeholder =
                        i18n::translate(locale, Key::SmartPlaylistNamePlaceholder);
                    modal.name_input.update(cx, |state, cx| {
                        state.set_placeholder(name_placeholder, window, cx);
                    });
                    let query_placeholder =
                        i18n::translate(locale, Key::SmartPlaylistQueryPlaceholder);
                    modal.query_input.update(cx, |state, cx| {
                        state.set_placeholder(query_placeholder, window, cx);
                    });
                    let min_play_count_placeholder =
                        i18n::translate(locale, Key::SmartPlaylistMinPlayCountPlaceholder);
                    modal.min_play_count_input.update(cx, |state, cx| {
                        state.set_placeholder(min_play_count_placeholder, window, cx);
                    });
                    let tag_placeholder = i18n::translate(locale, Key::SmartPlaylistTagPlaceholder);
                    modal.tag_input.update(cx, |state, cx| {
                        state.set_placeholder(tag_placeholder, window, cx);
                    });
                    let excluded_tags_placeholder =
                        i18n::translate(locale, Key::SmartPlaylistExcludedTagsPlaceholder);
                    modal.excluded_tags_input.update(cx, |state, cx| {
                        state.set_placeholder(excluded_tags_placeholder, window, cx);
                    });
                    let duration_placeholder =
                        i18n::translate(locale, Key::SmartPlaylistDurationPlaceholder);
                    modal.min_duration_input.update(cx, |state, cx| {
                        state.set_placeholder(duration_placeholder, window, cx);
                    });
                    modal.max_duration_input.update(cx, |state, cx| {
                        state.set_placeholder(duration_placeholder, window, cx);
                    });
                    let added_placeholder =
                        i18n::translate(locale, Key::SmartPlaylistAddedWithinPlaceholder);
                    modal.added_within_input.update(cx, |state, cx| {
                        state.set_placeholder(added_placeholder, window, cx);
                    });
                }
                Modal::BookmarkLabel(modal) => {
                    let label_placeholder = i18n::translate(locale, Key::BookmarkLabelPlaceholder);
                    modal.label_input.update(cx, |state, cx| {
                        state.set_placeholder(label_placeholder, window, cx);
                    });
                    let note_placeholder = i18n::translate(locale, Key::BookmarkNotePlaceholder);
                    modal.note_input.update(cx, |state, cx| {
                        state.set_placeholder(note_placeholder, window, cx);
                    });
                }
                Modal::Settings(modal) => {
                    let updates = [
                        (
                            &modal.subtitle_font,
                            i18n::translate(locale, Key::SettingsSubtitleFontPlaceholder),
                        ),
                        (
                            &modal.ytdl_path_input,
                            i18n::translate(locale, Key::SettingsYtdlPathPlaceholder),
                        ),
                        (
                            &modal.proxy_input,
                            i18n::translate(locale, Key::SettingsProxyPlaceholder),
                        ),
                        (
                            &modal.user_agent_input,
                            i18n::translate(locale, Key::SettingsUserAgentPlaceholder),
                        ),
                        (
                            &modal.referrer_input,
                            i18n::translate(locale, Key::SettingsReferrerPlaceholder),
                        ),
                        (
                            &modal.chapter_skip_intro,
                            i18n::translate(locale, Key::SettingsChapterIntroPatternsPlaceholder),
                        ),
                        (
                            &modal.chapter_skip_outro,
                            i18n::translate(locale, Key::SettingsChapterOutroPatternsPlaceholder),
                        ),
                        (
                            &modal.preferred_audio_input,
                            i18n::translate(locale, Key::SettingsPreferredAudioPlaceholder),
                        ),
                        (
                            &modal.preferred_subtitle_input,
                            i18n::translate(locale, Key::SettingsPreferredSubtitlePlaceholder),
                        ),
                        (
                            &modal.subtitle_border_color_input,
                            i18n::translate(locale, Key::SettingsColorHexPlaceholder),
                        ),
                        (
                            &modal.export_ffmpeg_path_input,
                            i18n::translate(locale, Key::SettingsFfmpegPathPlaceholder),
                        ),
                        (
                            &modal.audio_output_device_input,
                            i18n::translate(locale, Key::AudioDeviceAuto),
                        ),
                    ];
                    for (input, placeholder) in updates {
                        let placeholder = placeholder.to_string();
                        input.update(cx, |state, cx| {
                            state.set_placeholder(placeholder, window, cx);
                        });
                    }
                    let textarea_updates = [
                        (
                            &modal.headers_input,
                            i18n::translate(locale, Key::SettingsHeadersPlaceholder),
                        ),
                        (
                            &modal.extra_mpv_options_input,
                            i18n::translate(locale, Key::SettingsExtraMpvOptionsPlaceholder),
                        ),
                    ];
                    for (input, placeholder) in textarea_updates {
                        let placeholder = placeholder.to_string();
                        input.update(cx, |state, cx| {
                            state.set_placeholder(placeholder, window, cx);
                        });
                    }
                    // --- Subtitle Study Tools ---
                    let placeholder =
                        i18n::translate(locale, Key::SettingsOpenSubtitlesPlaceholder);
                    modal.opensubtitles_api_key_input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                    // --- Video Crop, Export & Danmaku ---
                    let placeholder =
                        i18n::translate(locale, Key::DanmakuBlocklistPlaceholder).to_string();
                    modal.danmaku_blocklist_input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
                Modal::GlobalSearch(modal) => {
                    let placeholder = i18n::translate(locale, Key::GlobalSearchPlaceholder);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
                // --- Subtitle Study Tools ---
                Modal::SubtitleSearch(modal) => {
                    let query = i18n::translate(locale, Key::SubtitleSearchQueryPlaceholder);
                    modal.query.update(cx, |state, cx| {
                        state.set_placeholder(query, window, cx);
                    });
                    let language = i18n::translate(locale, Key::SubtitleSearchLanguagePlaceholder);
                    modal.language.update(cx, |state, cx| {
                        state.set_placeholder(language, window, cx);
                    });
                }
                Modal::MediaInfo(_) => {}
                Modal::SaveShaderPreset(modal) => {
                    let placeholder = i18n::translate(locale, Key::SaveShaderPresetPlaceholder);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
                Modal::SaveEqPreset(modal) => {
                    let placeholder = i18n::translate(locale, Key::SaveEqPresetPlaceholder);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
                // --- Audio Visuals, Tags & Groups ---
                Modal::EditAudioTags(modal) => {
                    let fields = [
                        (&modal.title_input, Key::TagTitle),
                        (&modal.artist_input, Key::TagArtist),
                        (&modal.album_input, Key::TagAlbum),
                    ];
                    for (input, key) in fields {
                        let placeholder = i18n::translate(locale, key);
                        input.update(cx, |state, cx| {
                            state.set_placeholder(placeholder, window, cx);
                        });
                    }
                }
                // --- Video Crop, Export & Danmaku ---
                Modal::ExportClip(modal) => {
                    let placeholder = "0.00";
                    for input in [&modal.start_input, &modal.end_input] {
                        input.update(cx, |state, cx| {
                            state.set_placeholder(placeholder, window, cx);
                        });
                    }
                }
                // --- Profiles & Workflow ---
                Modal::CommandPalette(modal) => {
                    let placeholder = i18n::translate(locale, Key::CommandPalettePlaceholder);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
                Modal::SaveProfile(modal) => {
                    let placeholder = i18n::translate(locale, Key::SaveProfilePlaceholder);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
            }
        }
    }

    pub(crate) fn reload_library(&mut self, cx: &mut Context<Self>) {
        let folders = self.controller.library_folders();
        let query = self.library_filter.read(cx).value().trim().to_string();
        let (tags, watched_uris, progress, item_tags) = {
            let db = self.controller.db();
            (
                db.list_tags().unwrap_or_default(),
                db.watched_uris().unwrap_or_default(),
                db.playback_progress_by_uri().unwrap_or_default(),
                db.all_media_tags().unwrap_or_default(),
            )
        };
        clear_unavailable_selected_tag(&mut self.library_grid.selected_tag, &tags);
        let signature = format!(
            "{:?}|{:?}|{:?}|{}|{:?}",
            self.library_kind_filter,
            self.library_sort,
            self.library_grid.watched_filter,
            query,
            self.library_grid.selected_tag
        );
        if self.library_query_signature.as_deref() != Some(signature.as_str()) {
            self.library_query_signature = Some(signature);
            self.library_page_limit = LIBRARY_PAGE_SIZE;
            self.library_grid.note_filter_changed();
        }
        let watched_filter = match self.library_grid.watched_filter {
            crate::library_grid::LibraryWatchedFilter::All => None,
            crate::library_grid::LibraryWatchedFilter::Unwatched => Some(false),
            crate::library_grid::LibraryWatchedFilter::Watched => Some(true),
        };
        let selected_tag = self.library_grid.selected_tag.clone();
        let page_limit = self.library_page_limit.max(LIBRARY_PAGE_SIZE);
        let items = self.controller.library_items_filtered_sorted(
            self.library_kind_filter,
            &query,
            self.library_sort,
            watched_filter,
            selected_tag.as_deref(),
            0..page_limit,
        );
        let total_count = self.controller.library_items_filtered_count(
            self.library_kind_filter,
            &query,
            watched_filter,
            selected_tag.as_deref(),
        );
        let filtered = crate::library_grid::filter_library_items(
            &items,
            self.library_grid.watched_filter,
            selected_tag.as_deref(),
            &item_tags,
            &watched_uris,
        );
        self.library_folders = folders;
        self.library_tags = tags;
        self.library_watched_uris = watched_uris;
        self.library_progress = progress;
        self.library_item_tags = item_tags;
        let loaded_count = items.len();
        let (total_count, has_more) = library_page_counts(total_count, loaded_count);
        self.library_total_count = total_count;
        self.library_has_more = has_more;
        self.library_items = filtered;
        self.library_dirty = false;
    }

    /// Drain background video metadata probe results in small batches,
    /// persist them through the controller and refill the worker queue with
    /// one bounded page of local library videos still missing metadata.
    pub(crate) fn pump_video_metadata_probe(&mut self, cx: &mut Context<Self>) -> bool {
        if self.shut_down {
            return false;
        }
        let Some(worker) = self.video_probe_worker.as_ref() else {
            return false;
        };
        let results = worker.try_recv_batch(VIDEO_PROBE_APPLY_BATCH);
        let mut dirty = false;
        for result in results {
            let Some((expected_modified_at, stale)) =
                self.video_probe_queue.take_in_flight_status(&result.uri)
            else {
                continue;
            };
            if stale {
                tracing::debug!(
                    uri = %result.uri,
                    "discarding pre-refresh video metadata probe result"
                );
                continue;
            }
            let metadata = match result.metadata {
                Some(metadata) if !metadata.is_empty() => metadata,
                _ => {
                    if let Some(error) = result.error {
                        tracing::debug!(uri = %result.uri, %error, "video metadata probe skipped");
                    }
                    self.video_probe_queue.mark_failed(&result.uri);
                    continue;
                }
            };
            let partial = metadata.duration_secs.is_none()
                || metadata.video_width.is_none()
                || metadata.video_height.is_none();
            match self.controller.update_probed_video_metadata(
                &result.uri,
                expected_modified_at,
                metadata.duration_secs,
                metadata.video_width,
                metadata.video_height,
            ) {
                Ok((events, VideoMetadataUpdateOutcome::Updated)) => {
                    if partial {
                        self.video_probe_queue.mark_partial_completed(&result.uri);
                    }
                    if events.contains(&ControllerEvent::LibraryChanged) {
                        dirty = true;
                        self.library_dirty = true;
                    }
                }
                Ok((_, VideoMetadataUpdateOutcome::Unchanged)) => {
                    if partial {
                        self.video_probe_queue.mark_partial_completed(&result.uri);
                    }
                }
                Ok((_, VideoMetadataUpdateOutcome::Stale)) => {
                    tracing::debug!(
                        uri = %result.uri,
                        "discarding stale video metadata probe for replaced file"
                    );
                    self.video_probe_queue.mark_stale();
                }
                Err(err) => {
                    tracing::warn!(
                        %err,
                        uri = %result.uri,
                        "failed to persist probed video metadata"
                    );
                    self.video_probe_queue.mark_failed(&result.uri);
                }
            }
        }
        if dirty && self.sidebar_visible && self.sidebar_tab == SidebarTab::Library {
            self.reload_library(cx);
        }

        if self
            .video_probe_queue
            .should_fetch_candidates(VIDEO_PROBE_REFILL_THRESHOLD)
        {
            let page = self.controller.missing_video_metadata_items_after(
                VIDEO_PROBE_SCAN_LIMIT,
                self.video_probe_queue.cursor(),
            );
            for request in self
                .video_probe_queue
                .enqueue_page(&page, VIDEO_PROBE_SCAN_LIMIT)
            {
                if let Some(worker) = self.video_probe_worker.as_ref() {
                    worker.request(request);
                }
            }
        }
        dirty
    }

    /// Increase the Library tab page size and reload the next rows.
    pub(crate) fn load_more_library(&mut self, cx: &mut Context<Self>) {
        if !self.library_has_more {
            return;
        }
        self.library_page_limit = self.library_page_limit.saturating_add(LIBRARY_PAGE_SIZE);
        self.reload_library(cx);
    }

    pub(crate) fn reload_favorites(&mut self, cx: &mut Context<Self>) {
        let query = self.favorites_filter.read(cx).value().trim().to_string();
        self.favorites = self.controller.favorites(&query);
        self.favorites_dirty = false;
    }

    /// Enter or leave the Mini Player window mode.
    pub(super) fn enter_mini_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_mode {
            return;
        }
        if mini_player_entry_exits_fullscreen(window.is_fullscreen()) {
            window.toggle_fullscreen();
        }
        self.pre_mini_size = Some(window.bounds().size);
        self.pre_mini_sidebar = self.sidebar_visible;
        self.pre_mini_always_on_top = self.always_on_top;
        self.sidebar_visible = false;
        self.clear_library_thumbnails(window);
        self.open_menu = None;
        self.context_menu = None;
        self.show_stats = false;
        self.hud_hovered = false;
        self.title_bar_hovered = false;
        self.mini_player_hovered = false;
        self.mini_seek_dragging = false;
        self.cancel_pending_stage_click();
        self.close_modal(window, cx);
        self.clear_seek_hover(window, cx);
        let snapshot = self.controller.snapshot().clone();
        let has_video = snapshot.has_video
            && snapshot
                .metadata
                .as_ref()
                .map(|meta| meta.has_video)
                .unwrap_or(false);
        let aspect = snapshot
            .metadata
            .as_ref()
            .and_then(|meta| match (meta.width, meta.height) {
                (Some(width), Some(height)) if width > 0 && height > 0 => {
                    Some(width as f32 / height as f32)
                }
                _ => None,
            })
            .or_else(|| {
                (snapshot.stats.video_width > 0 && snapshot.stats.video_height > 0).then_some(
                    snapshot.stats.video_width as f32 / snapshot.stats.video_height as f32,
                )
            });
        let target = mini_player::mini_window_size(has_video, aspect);
        self.mini_mode = true;
        window.resize(target);
        if self
            .controller
            .config()
            .appearance
            .mini_player_always_on_top
        {
            use lumina_platform::{AlwaysOnTopOutcome, set_always_on_top};
            match set_always_on_top(window, true) {
                AlwaysOnTopOutcome::Applied(applied) => self.always_on_top = applied,
                AlwaysOnTopOutcome::WaylandCompositorManaged => {
                    // Never auto-open the compositor window menu on entry.
                    self.always_on_top = false;
                }
                AlwaysOnTopOutcome::Unsupported(_) => {
                    self.always_on_top = false;
                }
            }
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        window.focus(&self.focus_handle, cx);
        self.osd.show(
            i18n::translate(self.locale, Key::MiniPlayerEntered),
            Instant::now(),
        );
        cx.notify();
    }

    pub(crate) fn exit_mini_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.mini_mode {
            return;
        }
        self.mini_mode = false;
        self.mini_seek_dragging = false;
        self.cancel_pending_stage_click();
        if let Some(size) = self.pre_mini_size.take() {
            window.resize(size);
        }
        self.sidebar_visible = self.pre_mini_sidebar;
        let restore_pin = self.pre_mini_always_on_top;
        if self.always_on_top != restore_pin {
            use lumina_platform::{AlwaysOnTopOutcome, set_always_on_top};
            match set_always_on_top(window, restore_pin) {
                AlwaysOnTopOutcome::Applied(applied) => self.always_on_top = applied,
                AlwaysOnTopOutcome::WaylandCompositorManaged => {
                    self.always_on_top = restore_pin;
                }
                AlwaysOnTopOutcome::Unsupported(_) => self.always_on_top = restore_pin,
            }
        } else {
            self.always_on_top = restore_pin;
        }
        if self.sidebar_visible {
            match self.sidebar_tab {
                SidebarTab::History => self.reload_history(cx),
                SidebarTab::Saved => self.reload_saved_playlists(cx),
                SidebarTab::Library => self.reload_library(cx),
                SidebarTab::Favorites => self.reload_favorites(cx),
                SidebarTab::Playlist => {}
                // --- Subtitle Study Tools ---
                SidebarTab::Transcript => {}
            }
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        self.title_bar_hovered = false;
        self.mini_player_hovered = false;
        window.focus(&self.focus_handle, cx);
        self.osd.show(
            i18n::translate(self.locale, Key::MiniPlayerExited),
            Instant::now(),
        );
        cx.notify();
    }

    /// Open the native folder picker and add + scan the selected library folder.
    pub(crate) fn add_library_folder_dialog(&mut self, cx: &mut Context<Self>) {
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            let Some(folder) = lumina_platform::dialog::pick_folder(&labels).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let events = this.controller.add_library_folder(&folder);
                this.apply_and_show(events, cx);
                this.library_folders = this.controller.library_folders();
                let canonical = std::fs::canonicalize(&folder)
                    .unwrap_or_else(|_| folder.clone())
                    .to_string_lossy()
                    .into_owned();
                if let Some(found) =
                    this.controller.library_folders().into_iter().find(|entry| {
                        entry.path == canonical || entry.path == folder.to_string_lossy()
                    })
                {
                    this.osd.show(
                        i18n::translate(this.locale, Key::FolderAddedScanning),
                        Instant::now(),
                    );
                    this.start_library_scan(found.id, found.path, cx);
                }
                this.library_dirty = true;
                this.reload_library(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn rescan_library_folder(&mut self, folder_id: i64, cx: &mut Context<Self>) {
        let Some(folder) = self
            .controller
            .library_folders()
            .into_iter()
            .find(|folder| folder.id == folder_id)
        else {
            return;
        };
        self.start_library_scan(folder_id, folder.path, cx);
    }

    pub(crate) fn start_library_scan(
        &mut self,
        folder_id: i64,
        path: String,
        cx: &mut Context<Self>,
    ) {
        self.library_scan_count = self.library_scan_count.saturating_add(1);
        cx.notify();
        let fingerprints = self.controller.folder_fingerprints(folder_id);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { scan_library_folder(Path::new(&path), &fingerprints) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.library_scan_count = this.library_scan_count.saturating_sub(1);
                let locale = this.locale;
                match result {
                    Ok(items) => {
                        let count = items.len();
                        let events = this.controller.apply_library_scan(folder_id, items);
                        let synced = library_scan_events_succeeded(&events);
                        let _ = this.apply_controller_events(events, cx);
                        if synced {
                            this.reload_library(cx);
                            this.osd.show(
                                locale.fmt(Key::FolderScanFinished, &[&count.to_string()]),
                                Instant::now(),
                            );
                        }
                    }
                    Err(err) => {
                        this.osd.show(
                            locale.fmt(Key::FolderScanFailed, &[&err.to_string()]),
                            Instant::now(),
                        );
                    }
                }
                if this.library_scan_count == 0 && !this.library_pending_rescans.is_empty() {
                    let pending: Vec<i64> = this.library_pending_rescans.drain().collect();
                    for folder_id in pending {
                        this.rescan_library_folder(folder_id, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Position shown on the seek bar: drag preview while scrubbing, otherwise
    /// the live track-relative playback position.
    pub(crate) fn displayed_position(&self) -> f64 {
        preview_displayed_position(self.controller.snapshot(), self.seek_preview)
    }

    // ------------------------------------------------------------------
    // Interaction helpers
    // ------------------------------------------------------------------

    pub(super) fn on_seek_slider_event(&mut self, event: &SliderEvent, cx: &mut Context<Self>) {
        match event {
            SliderEvent::Change(value) => {
                if let SliderValue::Single(value) = value {
                    self.seek_dragging = true;
                    self.seek_preview = Some((*value as f64 / 1000.0).clamp(0.0, 1.0));
                    self.controls_visible = true;
                    self.last_mouse_activity = Instant::now();
                    cx.notify();
                }
            }
            SliderEvent::Release(value) => {
                if let SliderValue::Single(value) = value {
                    self.seek_dragging = false;
                    self.seek_preview = None;
                    let target = slider_seek_target_secs(self.controller.snapshot(), *value);
                    if let Some(target) = target {
                        let events = self.controller.seek_track_relative(target);
                        self.apply_and_show(events, cx);
                    } else {
                        cx.notify();
                    }
                }
            }
        }
    }

    pub(super) fn on_volume_slider_event(&mut self, event: &SliderEvent, cx: &mut Context<Self>) {
        let capabilities_snapshot = self.controller.snapshot().capabilities.clone();
        match event {
            SliderEvent::Change(value) => {
                if let SliderValue::Single(value) = value {
                    self.volume_dragging = true;
                    self.controls_visible = true;
                    self.last_mouse_activity = Instant::now();
                    let target = crate::capabilities::clamp_volume_for_capabilities(
                        &capabilities_snapshot,
                        *value as f64,
                    );
                    let events = self.controller.set_volume(target);
                    self.apply_and_show(events, cx);
                }
            }
            SliderEvent::Release(value) => {
                if let SliderValue::Single(value) = value {
                    self.volume_dragging = false;
                    let target = crate::capabilities::clamp_volume_for_capabilities(
                        &capabilities_snapshot,
                        *value as f64,
                    );
                    let events = self.controller.set_volume(target);
                    self.apply_and_show(events, cx);
                }
            }
        }
    }

    pub(super) fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (progress, volume) = {
            let snapshot = self.controller.snapshot();
            (display_progress(snapshot), snapshot.volume)
        };
        if !self.seek_dragging {
            let target = (progress * 1000.0).round();
            let current = match self.seek_slider.read(cx).value() {
                SliderValue::Single(value) => value,
                _ => -1.0,
            };
            if (current - target).abs() >= 1.0 {
                self.seek_slider
                    .update(cx, |state, cx| state.set_value(target, window, cx));
            }
        }
        if !self.volume_dragging {
            let target = volume as f32;
            let current = match self.volume_slider.read(cx).value() {
                SliderValue::Single(value) => value,
                _ => -1.0,
            };
            if (current - target).abs() >= 0.5 {
                self.volume_slider
                    .update(cx, |state, cx| state.set_value(target, window, cx));
            }
        }
    }

    // ------------------------------------------------------------------
    // Frame and audio-view management
    // ------------------------------------------------------------------

    /// Replace the displayed video frame, strictly releasing the previous
    /// `RenderImage` from GPUI's sprite atlas.
    pub(super) fn install_frame(&mut self, frame: VideoFrame, window: &mut Window) {
        let Some(render_image) = video_canvas::render_image_from_frame(frame, &self.frames) else {
            return;
        };
        if let Some(previous) = self.current_frame.replace(render_image) {
            let _ = window.drop_image(previous);
        }
    }

    /// Discard a pending dropped lyric when the source changed, stopped or
    /// stopped being loaded after an open failure.
    pub(crate) fn prune_pending_drop_lyrics(&mut self) {
        if self.pending_drop_lyrics.is_none() {
            return;
        }
        let snapshot = self.controller.snapshot();
        let source_key = snapshot.source.as_ref().map(MediaSource::storage_uri);
        prune_pending_drop_lyrics_state(
            &mut self.pending_drop_lyrics,
            source_key.as_deref(),
            snapshot.status,
        );
    }

    /// Consume the pending dropped lyric once the matching audio view has
    /// finished its asynchronous metadata/lyrics initialization.
    fn take_pending_drop_lyrics_for_audio(&mut self, initialized_key: &str) -> Option<PathBuf> {
        let snapshot = self.controller.snapshot();
        let source_key = snapshot.source.as_ref().map(MediaSource::storage_uri);
        take_pending_drop_lyrics_state(
            &mut self.pending_drop_lyrics,
            initialized_key,
            source_key.as_deref(),
            snapshot.status,
        )
    }

    /// Keep the audio view metadata / artwork in sync with the loaded media.
    /// File parsing, artwork decoding/caching and lyric loading run off the UI
    /// thread; stale completions are discarded by key + token.
    /// Returns true when the displayed audio source changed.
    pub(super) fn sync_audio_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.prune_pending_drop_lyrics();
        let (audio_mode, key, source_path, query_cache_key) = {
            let snapshot = self.controller.snapshot();
            let audio_mode = snapshot
                .metadata
                .as_ref()
                .is_some_and(|meta| !meta.has_video);
            if audio_mode {
                let key = Some(actions::audio_track_key(snapshot));
                let path = snapshot
                    .source
                    .as_ref()
                    .and_then(|source| source.local_path().map(Path::to_path_buf));
                // Local metadata is cleared for non-local streams, matching the
                // query key used by the save actions for streams.
                let query_cache_key =
                    actions::lyrics_query_cache_key(snapshot, None, path.as_deref());
                (true, key, path, query_cache_key)
            } else {
                (false, None, None, None)
            }
        };
        if audio_mode {
            if self.audio_loaded_key == key && key.is_some() {
                return false;
            }
            let key_string = key.clone().unwrap_or_default();
            self.audio_loaded_key = key;
            self.lyrics_fetch_token = self.lyrics_fetch_token.wrapping_add(1);
            self.audio_load_token = self.audio_load_token.wrapping_add(1);
            self.audio_metadata_revision = self.audio_metadata_revision.wrapping_add(1);
            self.audio_lyrics_revision = self.audio_lyrics_revision.wrapping_add(1);
            let load_token = self.audio_load_token;
            let metadata_revision = self.audio_metadata_revision;
            let lyrics_revision = self.audio_lyrics_revision;
            if let Some(previous) = self.current_frame.take() {
                let _ = window.drop_image(previous);
            }
            if let Some(previous) = self.audio_artwork.take() {
                let _ = window.drop_image(previous);
            }
            self.audio_metadata = None;
            self.audio_lyrics = None;
            // --- Audiophile Engine ---
            self.lyrics_fetching = false;
            self.last_lyric_index = None;
            self.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
            self.art_url = None;
            // --- Audio Visuals, Tags & Groups ---
            self.audio_backdrop = None;
            self.audio_analysis_frame = lumina_core::AnalysisFrame::default();
            self.audio_analysis_seen = self.audio_exchange.generation();
            self.audio_path = source_path;
            if let Some(path) = self.audio_path.clone() {
                let uri = MediaSource::LocalPath(path.clone()).storage_uri();
                let ranged = self.controller.snapshot().has_track_range();
                let load_path = path.clone();
                cx.spawn_in(window, async move |this, cx| {
                    let loaded = cx
                        .background_executor()
                        .spawn(async move {
                            let metadata = match extract_audio_metadata(&load_path) {
                                Ok(metadata) => Some(metadata),
                                Err(err) => {
                                    tracing::debug!(
                                        %err,
                                        path = %load_path.display(),
                                        "audio metadata unavailable"
                                    );
                                    None
                                }
                            };
                            let mut artwork_pixels = None;
                            let mut backdrop = None;
                            let mut art_url = None;
                            if let Some(metadata) = metadata.as_ref()
                                && let Some(artwork) = metadata.artwork.as_ref()
                            {
                                artwork_pixels = crate::audio_view::decode_artwork_pixels(artwork);
                                backdrop = crate::visualizer_view::artwork_colors(artwork);
                                match cache_audio_artwork(&uri, artwork) {
                                    Ok(cached) => {
                                        art_url =
                                            crate::audio_view::cached_artwork_file_uri(&cached);
                                    }
                                    Err(err) => {
                                        tracing::debug!(%err, "failed to cache audio artwork");
                                    }
                                }
                            }
                            let embedded_lyrics = metadata
                                .as_ref()
                                .and_then(|metadata| metadata.lyrics.as_deref());
                            let cached_track = ranged
                                .then(|| lumina_core::lyrics_cache_path_for_query(&key_string, ""));
                            let fallback = load_lyrics_for_audio(&load_path, embedded_lyrics);
                            let lyrics = cached_track
                                .and_then(|path| {
                                    let bytes = std::fs::read(&path).ok()?;
                                    let mut lyrics = parse_lrc(
                                        &decode_lyrics_bytes(&bytes),
                                        LyricsSource::SidecarFile,
                                    )?;
                                    lyrics.source_path = Some(path);
                                    Some(lyrics)
                                })
                                .or_else(|| {
                                    if fallback.as_ref().is_some_and(|lyrics| lyrics.synced) {
                                        return fallback;
                                    }
                                    if ranged
                                        && let Some(plain) = lumina_core::lyrics_online::load_cached_plain_lyrics_for_query(
                                            &key_string,
                                            "",
                                        )
                                    {
                                        return Some(plain);
                                    }
                                    fallback
                                });
                            AudioViewLoadResult {
                                token: load_token,
                                key: key_string,
                                metadata_revision,
                                lyrics_revision,
                                metadata,
                                artwork_pixels,
                                backdrop,
                                art_url,
                                lyrics,
                            }
                        })
                        .await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.apply_audio_view_load(loaded, window, cx);
                    });
                })
                .detach();
            } else if let Some((title, artist)) = query_cache_key {
                let key = key_string;
                cx.spawn_in(window, async move |this, cx| {
                    let lyrics = cx
                        .background_executor()
                        .spawn(async move {
                            load_query_cached_lyrics(
                                &lumina_core::lyrics_cache_dir(),
                                &lumina_core::lyrics_online::plain_lyrics_cache_dir(),
                                &title,
                                &artist,
                            )
                        })
                        .await;
                    let loaded = AudioViewLoadResult {
                        token: load_token,
                        key,
                        metadata_revision,
                        lyrics_revision,
                        metadata: None,
                        artwork_pixels: None,
                        backdrop: None,
                        art_url: None,
                        lyrics,
                    };
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.apply_audio_view_load(loaded, window, cx);
                    });
                })
                .detach();
            }
            true
        } else {
            let mut changed = false;
            if self.audio_loaded_key.take().is_some() {
                changed = true;
                self.lyrics_fetch_token = self.lyrics_fetch_token.wrapping_add(1);
                self.audio_load_token = self.audio_load_token.wrapping_add(1);
                self.audio_metadata_revision = self.audio_metadata_revision.wrapping_add(1);
                self.audio_lyrics_revision = self.audio_lyrics_revision.wrapping_add(1);
                self.audio_lyrics = None;
                self.lyrics_fetching = false;
                self.last_lyric_index = None;
                self.show_lyrics = true;
                self.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
            }
            if let Some(previous) = self.audio_artwork.take() {
                let _ = window.drop_image(previous);
                changed = true;
            }
            if let Some(previous) = self.art_url.take() {
                let _ = previous;
                changed = true;
            }
            if self.audio_metadata.take().is_some() {
                changed = true;
            }
            // --- Audio Visuals, Tags & Groups ---
            if self.audio_backdrop.take().is_some() {
                changed = true;
            }
            self.audio_analysis_frame = lumina_core::AnalysisFrame::default();
            self.audio_analysis_seen = self.audio_exchange.generation();
            self.audio_path = None;
            changed
        }
    }

    fn apply_audio_view_load(
        &mut self,
        result: AudioViewLoadResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !audio_load_is_current(
            self.audio_loaded_key.as_deref(),
            self.audio_load_token,
            &result.key,
            result.token,
        ) {
            return;
        }
        if audio_metadata_load_is_current(self.audio_metadata_revision, result.metadata_revision) {
            if let Some(previous) = self.audio_artwork.take() {
                let _ = window.drop_image(previous);
            }
            self.audio_metadata = result.metadata;
            self.audio_artwork = result
                .artwork_pixels
                .and_then(crate::audio_view::render_decoded_artwork);
            self.audio_backdrop = result.backdrop;
            self.art_url = result.art_url;
        }
        if audio_lyrics_load_is_current(self.audio_lyrics_revision, result.lyrics_revision) {
            self.audio_lyrics = result.lyrics;
            self.show_lyrics = true;
            self.last_lyric_index = None;
            self.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
        }
        // A manually dropped LRC binds to this exact source and overrides any
        // sidecar/embedded lyrics once async audio initialization is done.
        if let Some(path) = self.take_pending_drop_lyrics_for_audio(&result.key) {
            self.load_lyrics_from_path(path, cx);
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Seek-bar hover preview & lyrics
    // ------------------------------------------------------------------

    pub(super) fn install_hover_thumbnail(&mut self, frame: ThumbnailFrame, window: &mut Window) {
        let Some(buffer) = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
        else {
            return;
        };
        let render_image = Arc::new(RenderImage::new(SmallVec::from_elem(
            image::Frame::new(buffer),
            1,
        )));
        if let Some(previous) = self.hover_thumbnail.replace(render_image) {
            let _ = window.drop_image(previous);
        }
        self.hover_thumbnail_key = Some((frame.uri, frame.bucket_secs));
    }

    pub(super) fn clear_hover_thumbnail(&mut self, window: &mut Window) {
        if let Some(previous) = self.hover_thumbnail.take() {
            let _ = window.drop_image(previous);
        }
        self.hover_thumbnail_key = None;
    }

    pub(crate) fn clear_seek_hover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys_changed = clear_seek_hover_state(
            &mut self.seek_hover,
            &mut self.hover_thumbnail_request_key,
            &mut self.hover_thumbnail_key,
        );
        let thumbnail_changed = self.hover_thumbnail.is_some();
        self.clear_hover_thumbnail(window);
        if keys_changed || thumbnail_changed {
            self.thumbnail_service.cancel_pending();
            cx.notify();
        }
    }

    pub(crate) fn update_seek_hover(
        &mut self,
        fraction: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let snapshot = self.controller.snapshot().clone();
        let duration = snapshot.duration;
        let Some(hover) = seek_hover_for_fraction(&snapshot, fraction) else {
            self.clear_seek_hover(window, cx);
            return;
        };
        self.seek_hover = Some(hover);

        let target = if self.controller.config().seek_thumbnails && snapshot.has_video {
            snapshot
                .source
                .as_ref()
                .filter(|source| source.local_path().is_some())
                .map(|source| {
                    let uri = source.storage_uri();
                    let bucket = thumbnail_bucket_secs(hover.absolute_position_secs, duration);
                    (source.clone(), (uri, bucket))
                })
        } else {
            None
        };

        match target {
            Some((source, key)) => {
                if self.hover_thumbnail_request_key.as_ref() != Some(&key) {
                    self.hover_thumbnail_request_key = Some(key.clone());
                    match self.thumbnail_service.request(
                        &source,
                        hover.absolute_position_secs,
                        duration,
                    ) {
                        Some(frame) => self.install_hover_thumbnail(frame, window),
                        None => {
                            if self.hover_thumbnail_key.as_ref() != Some(&key) {
                                self.clear_hover_thumbnail(window);
                            }
                        }
                    }
                }
            }
            None => {
                self.hover_thumbnail_request_key = None;
                if self.hover_thumbnail.is_some() {
                    self.clear_hover_thumbnail(window);
                }
                self.thumbnail_service.cancel_pending();
            }
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(super) fn handle_thumbnail_result(
        &mut self,
        frame: ThumbnailFrame,
        window: &mut Window,
    ) -> bool {
        let snapshot = self.controller.snapshot();
        let duration = snapshot.duration;
        let Some(hover) = self.seek_hover else {
            return false;
        };
        if !self.controller.config().seek_thumbnails
            || !snapshot.has_video
            || !duration.is_finite()
            || duration <= 0.0
        {
            return false;
        }
        let Some(source) = snapshot
            .source
            .as_ref()
            .filter(|source| source.local_path().is_some())
        else {
            return false;
        };
        if source.storage_uri() != frame.uri {
            return false;
        }
        let expected_bucket = thumbnail_bucket_secs(hover.absolute_position_secs, duration);
        if expected_bucket != frame.bucket_secs {
            return false;
        }
        self.install_hover_thumbnail(frame, window);
        true
    }

    pub(super) fn pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shut_down {
            return;
        }
        // --- Subtitle Study Tools ---
        if self.pending_subtitle_search_modal {
            self.pending_subtitle_search_modal = false;
            if self.modal.is_none() {
                self.open_subtitle_search_modal(window, cx);
            }
        }
        let mut dirty = false;
        let now = Instant::now();

        // Follow system light/dark appearance only in "System" theme mode.
        if self.controller.config().appearance.theme_mode == AppThemeMode::System {
            let appearance = window.appearance();
            if appearance != self.last_appearance {
                self.last_appearance = appearance;
                theme::apply_theme_mode(AppThemeMode::System, window, cx);
                dirty = true;
            }
        }

        // 1. Backend events.
        while let Ok(event) = self.event_rx.try_recv() {
            let events = self.controller.handle_backend_event(event);
            let should_quit = events.contains(&ControllerEvent::SleepTimerTriggeredQuit);
            if self.apply_controller_events(events, cx) {
                dirty = true;
            }
            if should_quit {
                self.shutdown(Some(window));
                window.remove_window();
                cx.quit();
                return;
            }
        }

        // 1a. Sleep timer tick (1-second resolution).
        if self.controller.snapshot().sleep_timer.is_active() {
            let elapsed_secs = now.duration_since(self.last_sleep_tick).as_secs();
            if elapsed_secs >= 1 {
                self.last_sleep_tick += Duration::from_secs(elapsed_secs);
                let (events, should_quit) = self.controller.tick_sleep_timer(elapsed_secs);
                if self.apply_controller_events(events, cx) {
                    dirty = true;
                }
                if should_quit {
                    self.shutdown(Some(window));
                    window.remove_window();
                    cx.quit();
                    return;
                }
            }
        } else {
            self.last_sleep_tick = now;
        }

        // 1b. Platform commands (MPRIS2 media keys, single-instance IPC).
        if let Some(rx) = self.platform_rx.clone() {
            while let Ok(command) = rx.try_recv() {
                self.handle_platform_command(command, window, cx);
                if self.shut_down {
                    return;
                }
                dirty = true;
            }
        }

        // 2. New video frames (event generation based, no upload when idle).
        if let Some(frame) = self.frames.take_if_newer(self.last_frame_generation) {
            self.last_frame_generation = frame.pts_generation;
            self.install_frame(frame, window);
            dirty = true;
        }

        // 2b. Seek-bar hover thumbnail results.
        if let Some(frame) = self.thumbnail_service.try_recv()
            && self.handle_thumbnail_result(frame, window)
        {
            dirty = true;
        }
        let snapshot_has_video = self.controller.snapshot().has_video;
        let thumbnails_enabled = self.controller.config().seek_thumbnails;
        if (!thumbnails_enabled || !snapshot_has_video)
            && (self.hover_thumbnail.is_some() || self.hover_thumbnail_request_key.is_some())
        {
            self.hover_thumbnail_request_key = None;
            self.clear_hover_thumbnail(window);
            self.thumbnail_service.cancel_pending();
            dirty = true;
        }

        // 3. Audio metadata / artwork sync and frame release in audio mode.
        if self.sync_audio_view(window, cx) {
            dirty = true;
        }

        // --- Audio Visuals, Tags & Groups ---
        // 3a. Poll the lock-light analysis exchange only while an audio-only
        //     item is actively playing with the visualizer enabled.
        {
            let snapshot = self.controller.snapshot();
            let mode = if capabilities::supports_feature(
                &snapshot.capabilities,
                BackendFeature::Visualizer,
            ) {
                self.controller.config().appearance.visualizer_mode
            } else {
                lumina_core::VisualizerMode::Off
            };
            let animate =
                crate::visualizer_view::should_animate(mode, snapshot.status, snapshot.has_video);
            if animate {
                if let Some(frame) = self.audio_exchange.take_if_newer(self.audio_analysis_seen) {
                    self.audio_analysis_seen = frame.generation;
                    self.audio_analysis_frame = frame;
                    dirty = true;
                }
            } else if self.audio_analysis_frame != lumina_core::AnalysisFrame::default() {
                self.audio_analysis_frame = lumina_core::AnalysisFrame::default();
                dirty = true;
            }
        }

        // 3b. Follow the active lyric line, scrolling only when it changes.
        let active_lyric = crate::audio_view::active_lyric_index(
            self.audio_lyrics.as_ref(),
            self.controller.snapshot(),
        );
        if active_lyric != self.last_lyric_index {
            self.last_lyric_index = active_lyric;
            if let Some(index) = active_lyric {
                self.lyrics_scroll_handle.scroll_to_item(index);
            }
            dirty = true;
        }
        // --- Subtitle Study Tools ---
        // Keep embedded subtitle extraction in sync with the active track and
        // start on-demand extraction while the Transcript tab is visible.
        if self.sync_embedded_transcript(cx, true) {
            dirty = true;
        }
        // Auto-scroll the Transcript tab to the active cue only while the
        // Transcript tab is actually visible; leaving the tab resets the
        // cached cue so switching back re-syncs once.
        if transcript_tracking_enabled(self.sidebar_visible, self.sidebar_tab) {
            let transcript_position = {
                let snapshot = self.controller.snapshot();
                snapshot.position - snapshot.subtitle_delay
            };
            let transcript_query = self.transcript_filter.read(cx).value().to_string();
            let document_revision = self.controller.subtitle_document_revision();
            let active_transcript = match self.controller.subtitle_document() {
                Some(document) => self.transcript_search_cache.borrow_mut().active_row_index(
                    document,
                    document_revision,
                    &transcript_query,
                    transcript_position,
                ),
                None => {
                    self.transcript_search_cache.borrow_mut().invalidate();
                    None
                }
            };
            if active_transcript != self.last_active_transcript_cue {
                self.last_active_transcript_cue = active_transcript;
                if let Some(index) = active_transcript {
                    self.transcript_scroll_handle
                        .scroll_to_item(index, ScrollStrategy::Nearest);
                }
                dirty = true;
            }
        }

        // --- Video Crop, Export & Danmaku ---
        if self.pump_danmaku(cx) {
            dirty = true;
        }

        // --- Profiles & Workflow ---
        // 3c. Hold-to-2x temporary speed activation/restore.
        if self.tick_hold_space(now, window, cx) {
            dirty = true;
        }

        // 4. OSD expiry.
        if self.osd.tick(now) {
            dirty = true;
        }

        // 5. Auto-hide the HUD after the configured pointer inactivity.
        let hud_auto_hide =
            Duration::from_secs_f32(self.controller.config().appearance.hud_auto_hide_secs);
        let has_source = self.controller.snapshot().source.is_some();
        if controls_should_auto_hide(HudAutoHideState {
            controls_visible: self.controls_visible,
            has_source,
            pointer_over_chrome: self.hud_hovered
                || self.title_bar_hovered
                || self.mini_player_hovered,
            overlay_open: self.open_menu.is_some()
                || self.modal.is_some()
                || self.context_menu.is_some(),
            dragging: self.seek_dragging || self.volume_dragging,
            idle: now.duration_since(self.last_mouse_activity),
            threshold: hud_auto_hide,
        }) {
            self.controls_visible = false;
            dirty = true;
        }

        // 6. Keep sliders in sync with playback state.
        self.sync_sliders(window, cx);

        // 7. Window title.
        let title = {
            let snapshot = self.controller.snapshot();
            if snapshot.title.trim().is_empty() {
                i18n::translate(self.locale, Key::AppName).to_string()
            } else {
                self.locale.fmt(Key::NewWindowTitle, &[&snapshot.title])
            }
        };
        if title != self.last_window_title {
            self.last_window_title = title.clone();
            window.set_window_title(&title);
        }

        // 8. Refresh history / saved playlists when their tab is visible and
        //    data changed.
        if self.history_dirty && self.sidebar_visible && self.sidebar_tab == SidebarTab::History {
            self.reload_history(cx);
            dirty = true;
        }
        if self.saved_playlists_dirty
            && self.sidebar_visible
            && self.sidebar_tab == SidebarTab::Saved
        {
            self.reload_saved_playlists(cx);
            dirty = true;
        }
        if self.library_dirty && self.sidebar_visible && self.sidebar_tab == SidebarTab::Library {
            self.reload_library(cx);
            dirty = true;
        }
        if self.favorites_dirty && self.sidebar_visible && self.sidebar_tab == SidebarTab::Favorites
        {
            self.reload_favorites(cx);
            dirty = true;
        }

        // 8b. Library poster grid thumbnails and eviction.
        self.pump_library_grid(window, cx);

        // 8c. Background video duration/resolution probe updates in batches.
        if self.pump_video_metadata_probe(cx) {
            dirty = true;
        }

        // 9. Mirror state to OS integrations (MPRIS2 / idle inhibitor).
        if let Some(platform) = &mut self.platform {
            let tag_artist = self
                .audio_metadata
                .as_ref()
                .and_then(|meta| meta.artist.as_deref());
            let tag_album = self
                .audio_metadata
                .as_ref()
                .and_then(|meta| meta.album.as_deref());
            let art_url = self.art_url.as_deref();
            let snapshot = self.controller.snapshot();
            let (artist, album) = resolved_track_metadata(snapshot, tag_artist, tag_album);
            if self.controller.config().desktop_notifications {
                let audio_only = snapshot
                    .metadata
                    .as_ref()
                    .is_some_and(|meta| !meta.has_video);
                // Wait for local audio metadata/artwork loading so the first
                // notification carries the artist/album instead of firing a
                // filename-only notification and duplicating on load.
                let ready = notification_is_ready(
                    snapshot.status,
                    audio_only,
                    self.audio_path.is_some(),
                    self.audio_metadata.is_some(),
                );
                if ready {
                    let metadata_title = self
                        .audio_metadata
                        .as_ref()
                        .and_then(|meta| meta.title.as_deref());
                    let title = notification_title(metadata_title, snapshot);
                    let current_key = notification_key(snapshot, &title);
                    if current_key.is_some() && current_key != self.last_notified_source {
                        self.last_notified_source = current_key;
                        platform.notify_track_change(
                            &title,
                            artist,
                            album,
                            i18n::notification_now_playing(self.locale),
                            art_url,
                        );
                    }
                }
            } else {
                self.last_notified_source = None;
            }
            let tray_labels = i18n::tray_labels(self.locale);
            let tray_update = lumina_platform::TrayUpdate {
                window_visible: !self.window_hidden_in_tray,
                labels: &tray_labels,
            };
            platform.update(
                snapshot,
                self.controller.playlist(),
                artist,
                album,
                art_url,
                &tray_update,
            );
        }

        if dirty {
            cx.notify();
        }
    }

    /// Keep the recursive library watcher in sync with config + folders.
    pub(crate) fn sync_library_watcher(&mut self) {
        let folders: Vec<PathBuf> = if self.controller.config().library_auto_watch {
            self.controller
                .library_folders()
                .into_iter()
                .map(|folder| PathBuf::from(folder.path))
                .collect()
        } else {
            Vec::new()
        };
        if folders == self.last_watched_folders {
            return;
        }
        if let Some(platform) = &self.platform {
            platform.watch_library_folders(folders.clone());
        }
        self.last_watched_folders = folders;
    }

    /// Apply a command originating from the desktop (MPRIS2, IPC).
    pub(super) fn handle_platform_command(
        &mut self,
        command: PlatformCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(command, PlatformCommand::Quit) {
            self.shutdown(Some(window));
            window.remove_window();
            cx.quit();
            return;
        }
        // --- Library Watch, Grid, Gestures & Tray ---
        if matches!(
            &command,
            PlatformCommand::Raise | PlatformCommand::OpenPaths { .. }
        ) {
            if self.window_hidden_in_tray {
                self.show_from_tray(window, cx);
            } else {
                cx.activate(true);
            }
        }
        match command {
            PlatformCommand::LibraryFolderChanged(path) => {
                if !self.controller.config().library_auto_watch {
                    return;
                }
                let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                let folders = self.controller.library_folders();
                let matching = matching_library_folder_ids(&folders, &path, &canonical);
                if !matching.is_empty() {
                    for folder_id in matching {
                        if self.library_scan_count > 0 {
                            self.library_pending_rescans.insert(folder_id);
                        } else {
                            self.rescan_library_folder(folder_id, cx);
                        }
                    }
                    self.library_dirty = true;
                    cx.notify();
                }
                return;
            }
            PlatformCommand::ToggleWindow => {
                self.toggle_window_visibility(window, cx);
                return;
            }
            _ => {}
        }
        let repeat = self.controller.snapshot().repeat_mode;
        let events = match command {
            PlatformCommand::Play => self.controller.play(),
            PlatformCommand::Pause => self.controller.pause(),
            PlatformCommand::TogglePlayPause => self.controller.toggle_pause(),
            PlatformCommand::Stop => self.controller.stop(),
            PlatformCommand::Next => self.controller.next_track(),
            PlatformCommand::Previous => self.controller.previous_track(),
            PlatformCommand::SeekRelativeMicros(micros) => {
                self.controller.seek_relative(micros as f64 / 1_000_000.0)
            }
            PlatformCommand::SetPositionMicros(micros) => self
                .controller
                .seek_track_relative(micros as f64 / 1_000_000.0),
            PlatformCommand::SetPositionForTrackMicros {
                track_id,
                position_micros,
            } => match lumina_platform::track_position_relative_secs(
                self.controller.snapshot(),
                track_id,
                position_micros,
            ) {
                Some(seconds) => self.controller.seek_track_relative(seconds),
                None => Vec::new(),
            },
            PlatformCommand::SetVolumePercent(percent) => {
                let target = capabilities::clamp_volume_for_capabilities(
                    &self.controller.snapshot().capabilities,
                    percent,
                );
                self.controller.set_volume(target)
            }
            PlatformCommand::SetRate(rate) => {
                let target = capabilities::clamp_speed_for_capabilities(
                    &self.controller.snapshot().capabilities,
                    rate,
                );
                self.controller.set_speed(target)
            }
            PlatformCommand::SetLoopStatus(status) => {
                let mode = loop_status_repeat_target(repeat, status);
                self.controller.set_repeat_mode(mode)
            }
            PlatformCommand::SetShuffle(shuffle) => match shuffle_repeat_target(repeat, shuffle) {
                Some(mode) => self.controller.set_repeat_mode(mode),
                None => Vec::new(),
            },
            PlatformCommand::OpenUri(uri) => {
                let source = source_from_arg(&uri);
                self.controller.open_source(source)
            }
            PlatformCommand::OpenPaths { paths, enqueue } => {
                let route = route_open_paths(&mut self.controller, &paths, enqueue);
                let ignored_subtitles = route.ignored_subtitles;
                self.apply_and_show(route.events, cx);
                if ignored_subtitles {
                    self.show_subtitle_capability_hint(cx);
                }
                if let Some(path) = route.danmaku_paths.into_iter().next() {
                    if self.controller.snapshot().source.is_some() {
                        self.load_danmaku_from_path(path, cx);
                    } else {
                        self.osd.show(
                            i18n::translate(self.locale, Key::OpenMediaBeforeDanmaku),
                            Instant::now(),
                        );
                        self.controls_visible = true;
                        self.last_mouse_activity = Instant::now();
                        cx.notify();
                    }
                }
                if let Some(path) = route.lyrics_paths.into_iter().next() {
                    self.load_lyrics_from_path(path, cx);
                }
                return;
            }
            PlatformCommand::Raise => {
                cx.activate(true);
                Vec::new()
            }
            PlatformCommand::Quit => unreachable!("handled above"),
            PlatformCommand::LibraryFolderChanged(_) | PlatformCommand::ToggleWindow => {
                unreachable!("handled above")
            }
        };
        self.apply_and_show(events, cx);
    }

    // ------------------------------------------------------------------
    // Viewport debounce
    // ------------------------------------------------------------------

    /// Called by the video canvas with the physical pixel size of its bounds.
    pub(crate) fn note_canvas_size(&mut self, width: u32, height: u32, cx: &mut Context<Self>) {
        if width == 0 || height == 0 {
            return;
        }
        let size = (width, height);
        if self.pending_viewport == Some(size) {
            return;
        }
        if self.pending_viewport.is_none() && self.last_viewport_sent == Some(size) {
            return;
        }
        self.pending_viewport = Some(size);
        self.viewport_token = self.viewport_token.wrapping_add(1);
        let token = self.viewport_token;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(VIEWPORT_DEBOUNCE).await;
            let _ = this.update(cx, |this, _cx| {
                if this.viewport_token != token {
                    return;
                }
                let Some((width, height)) = this.pending_viewport.take() else {
                    return;
                };
                if this.last_viewport_sent == Some((width, height)) {
                    return;
                }
                this.last_viewport_sent = Some((width, height));
                this.controller.resize_viewport(width, height);
            });
        })
        .detach();
    }

    // ------------------------------------------------------------------
    // Dialogs and drag-and-drop
    // ------------------------------------------------------------------

    fn show_subtitle_capability_hint(&mut self, cx: &mut Context<Self>) {
        self.osd.show(
            i18n::translate(self.locale, Key::CapabilityBackendUnsupported),
            Instant::now(),
        );
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(super) fn handle_drop_paths(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let mut media_files = Vec::new();
        let mut directories = Vec::new();
        let mut subtitles = Vec::new();
        let mut playlists = Vec::new();
        // --- Video Crop, Export & Danmaku ---
        let mut danmaku_paths = Vec::new();
        let mut lyrics_paths = Vec::new();
        for path in paths {
            if lumina_core::is_danmaku_path(&path) && path.is_file() {
                danmaku_paths.push(path);
            } else if is_playlist_path(&path) && path.is_file() {
                playlists.push(path);
            } else if path.is_dir() {
                directories.push(path);
            } else if is_subtitle_path(&path) {
                subtitles.push(path);
            } else if is_lyrics_path(&path) && path.is_file() {
                lyrics_paths.push(path);
            } else {
                media_files.push(path);
            }
        }

        let subtitles_supported =
            self.supports_feature(lumina_core::BackendFeature::ExternalSubtitles);
        let ignored_subtitles = !subtitles_supported && !subtitles.is_empty();
        if ignored_subtitles {
            subtitles.clear();
        }

        // A manual LRC can only be paired when the drop unambiguously carries
        // one local audio file and one lyric file for it.
        let drop_lyric_pair =
            pair_drop_lyrics(&media_files, &directories, &playlists, &lyrics_paths);

        let mut events = Vec::new();
        let had_source = self.controller.snapshot().source.is_some();
        let mut media_sources: Vec<MediaSource> = Vec::new();
        for dir in directories {
            media_sources.push(MediaSource::LocalPath(dir));
        }
        for path in media_files {
            media_sources.push(MediaSource::LocalPath(path));
        }

        if media_sources.is_empty() && !playlists.is_empty() {
            for (index, playlist) in playlists.into_iter().enumerate() {
                events.extend(self.controller.import_m3u_file(&playlist, index > 0));
            }
            self.apply_and_show(events, cx);
            if ignored_subtitles {
                self.show_subtitle_capability_hint(cx);
            }
            return;
        }

        if media_sources.is_empty() {
            if ignored_subtitles {
                self.show_subtitle_capability_hint(cx);
            }
            // --- Video Crop, Export & Danmaku ---
            let had_danmaku = !danmaku_paths.is_empty();
            if had_danmaku && !had_source {
                self.osd.show(
                    i18n::translate(self.locale, Key::OpenMediaBeforeDanmaku),
                    Instant::now(),
                );
                self.controls_visible = true;
                cx.notify();
            }
            if subtitles.is_empty() {
                if had_danmaku {
                    self.apply_and_show(events, cx);
                    if had_source {
                        for path in danmaku_paths {
                            self.load_danmaku_from_path(path, cx);
                        }
                    }
                }
                if let Some(path) = lyrics_paths.into_iter().next() {
                    self.load_lyrics_from_path(path, cx);
                }
                return;
            }
            if had_source {
                for subtitle in subtitles {
                    events.extend(self.controller.add_external_subtitle(subtitle));
                }
            } else {
                events.push(ControllerEvent::Osd(OsdMessage::OpenMediaBeforeSubtitles));
            }
            self.apply_and_show(events, cx);
            if had_danmaku && had_source {
                for path in danmaku_paths {
                    self.load_danmaku_from_path(path, cx);
                }
            }
            if let Some(path) = lyrics_paths.into_iter().next() {
                self.load_lyrics_from_path(path, cx);
            }
            return;
        }
        // Any new media open invalidates an older pending dropped lyric before
        // optionally binding a new one for this exact drop.
        self.pending_drop_lyrics = None;
        if subtitles.is_empty() {
            events.extend(self.controller.open_sources(media_sources));
        } else {
            events.extend(
                self.controller
                    .open_sources_with_subtitles(media_sources, subtitles),
            );
        }
        for playlist in playlists {
            events.extend(self.controller.import_m3u_file(&playlist, true));
        }
        let opened_state = events
            .iter()
            .any(|event| matches!(event, ControllerEvent::StateChanged));
        self.apply_and_show(events, cx);
        if ignored_subtitles {
            self.show_subtitle_capability_hint(cx);
        }
        if let Some(pair) = drop_lyric_pair {
            let expected_key = drop_lyric_target_key(&pair.media_path);
            let source_matches = self
                .controller
                .snapshot()
                .source
                .as_ref()
                .map(MediaSource::storage_uri)
                .as_deref()
                == Some(expected_key.as_str());
            if opened_state && source_matches {
                if self.audio_loaded_key.as_deref() == Some(expected_key.as_str()) {
                    self.load_lyrics_from_path(pair.lyrics_path, cx);
                } else {
                    self.pending_drop_lyrics = Some(PendingDropLyrics {
                        source_key: expected_key,
                        path: pair.lyrics_path,
                    });
                }
            }
        }
        // --- Video Crop, Export & Danmaku ---
        if let Some(path) = danmaku_paths.into_iter().next() {
            self.load_danmaku_from_path(path, cx);
        }
    }

    // ------------------------------------------------------------------
    // Keyboard actions
    // ------------------------------------------------------------------

    /// Persist position/queue/preferences and stop the backend. Idempotent.
    pub(crate) fn shutdown(&mut self, window: Option<&mut Window>) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        self.cancel_embedded_transcript();
        self.pending_drop_lyrics = None;
        if let Some(window) = window.as_deref() {
            let size = shutdown_window_size(
                window.is_fullscreen(),
                self.mini_mode,
                self.pre_mini_size,
                window.bounds().size,
            );
            if let Some(size) = size {
                let width = size.width.as_f32().round().max(0.0) as u32;
                let height = size.height.as_f32().round().max(0.0) as u32;
                if width > 0 && height > 0 {
                    self.controller.set_window_size(width, height);
                }
            }
        }
        if let Some(platform) = &mut self.platform {
            platform.shutdown();
        }
        if let Some(window) = window {
            self.clear_hover_thumbnail(window);
            if let Some(previous) = self.current_frame.take() {
                let _ = window.drop_image(previous);
            }
            if let Some(previous) = self.audio_artwork.take() {
                let _ = window.drop_image(previous);
            }
            self.library_grid.shutdown(Some(window));
        } else {
            self.library_grid.shutdown(None);
        }
        // --- Video Crop, Export & Danmaku ---
        for cancel in self.active_export_cancels.drain(..) {
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if let Some(worker) = self.video_probe_worker.as_ref() {
            worker.shutdown();
        }
        self.thumbnail_service.shutdown();
        self.controller.shutdown();
    }
}

/// True when controller events report that a library scan actually synced to
/// the database (rather than only surfacing an error OSD).
pub(crate) fn library_scan_events_succeeded(events: &[ControllerEvent]) -> bool {
    events.contains(&ControllerEvent::LibraryChanged)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DropLyricPair {
    media_path: PathBuf,
    lyrics_path: PathBuf,
}

/// Pair a manual LRC with a dropped media file only when the drop is an
/// unambiguous single local audio file plus one lyric file.
/// Local paths extracted from a platform/IPC `OpenPaths` batch.
#[derive(Debug, Default, PartialEq)]
struct OpenPathsBatch {
    media_sources: Vec<MediaSource>,
    playlists: Vec<PathBuf>,
    subtitles: Vec<PathBuf>,
    danmaku_paths: Vec<PathBuf>,
    lyrics_paths: Vec<PathBuf>,
}

/// Result of routing one `OpenPaths` batch through the controller.
#[derive(Debug, Default)]
struct OpenPathsRoute {
    events: Vec<ControllerEvent>,
    danmaku_paths: Vec<PathBuf>,
    lyrics_paths: Vec<PathBuf>,
    ignored_subtitles: bool,
}

fn classify_open_paths(paths: &[String]) -> OpenPathsBatch {
    let mut batch = OpenPathsBatch::default();
    for raw in paths {
        match source_from_arg(raw) {
            MediaSource::LocalPath(path) => {
                if lumina_core::is_danmaku_path(&path) && path.is_file() {
                    batch.danmaku_paths.push(path);
                } else if is_playlist_path(&path) && path.is_file() {
                    batch.playlists.push(path);
                } else if is_subtitle_path(&path) {
                    batch.subtitles.push(path);
                } else if is_lyrics_path(&path) && path.is_file() {
                    batch.lyrics_paths.push(path);
                } else {
                    batch.media_sources.push(MediaSource::LocalPath(path));
                }
            }
            other => batch.media_sources.push(other),
        }
    }
    batch
}

fn route_open_paths(
    controller: &mut PlaybackController,
    paths: &[String],
    enqueue: bool,
) -> OpenPathsRoute {
    let batch = classify_open_paths(paths);
    let had_source = controller.snapshot().source.is_some();
    let mut events = Vec::new();
    let OpenPathsBatch {
        media_sources,
        playlists,
        mut subtitles,
        danmaku_paths,
        lyrics_paths,
    } = batch;
    let subtitles_supported = controller
        .capabilities()
        .supports(lumina_core::BackendFeature::ExternalSubtitles);
    let ignored_subtitles = !subtitles_supported && !subtitles.is_empty();
    if ignored_subtitles {
        subtitles.clear();
    }

    if media_sources.is_empty() && !playlists.is_empty() {
        for (index, playlist) in playlists.iter().enumerate() {
            events.extend(controller.import_m3u_file(playlist, enqueue || index > 0));
        }
        return OpenPathsRoute {
            events,
            danmaku_paths: Vec::new(),
            lyrics_paths: Vec::new(),
            ignored_subtitles,
        };
    }

    if media_sources.is_empty() {
        if !subtitles.is_empty() {
            if had_source {
                for subtitle in subtitles {
                    events.extend(controller.add_external_subtitle(subtitle));
                }
            } else {
                events.push(ControllerEvent::Osd(OsdMessage::OpenMediaBeforeSubtitles));
            }
        }
        return OpenPathsRoute {
            events,
            danmaku_paths,
            lyrics_paths,
            ignored_subtitles,
        };
    }

    if subtitles.is_empty() {
        events.extend(if enqueue {
            controller.enqueue_sources(media_sources)
        } else {
            controller.open_sources(media_sources)
        });
    } else if enqueue {
        events.extend(controller.enqueue_sources(media_sources));
        for subtitle in subtitles {
            if had_source || controller.snapshot().source.is_some() {
                events.extend(controller.add_external_subtitle(subtitle));
            }
        }
    } else {
        events.extend(controller.open_sources_with_subtitles(media_sources, subtitles));
    }
    for playlist in playlists {
        events.extend(controller.import_m3u_file(&playlist, true));
    }
    OpenPathsRoute {
        events,
        danmaku_paths,
        lyrics_paths,
        ignored_subtitles,
    }
}

fn pair_drop_lyrics(
    media_files: &[PathBuf],
    directories: &[PathBuf],
    playlists: &[PathBuf],
    lyrics_paths: &[PathBuf],
) -> Option<DropLyricPair> {
    if !directories.is_empty() || !playlists.is_empty() {
        return None;
    }
    let [media_path] = media_files else {
        return None;
    };
    let [lyrics_path] = lyrics_paths else {
        return None;
    };
    if lumina_core::classify_media_path(media_path) != Some(lumina_core::MediaKind::Audio)
        || lumina_core::is_cue_path(media_path)
    {
        return None;
    }
    Some(DropLyricPair {
        media_path: media_path.clone(),
        lyrics_path: lyrics_path.clone(),
    })
}

fn drop_lyric_target_key(media_path: &Path) -> String {
    MediaSource::LocalPath(media_path.to_path_buf()).storage_uri()
}

fn pending_drop_lyrics_matches(
    pending: &PendingDropLyrics,
    current_source_key: Option<&str>,
    status: PlaybackStatus,
) -> bool {
    current_source_key == Some(pending.source_key.as_str()) && status != PlaybackStatus::Stopped
}

fn prune_pending_drop_lyrics_state(
    pending: &mut Option<PendingDropLyrics>,
    current_source_key: Option<&str>,
    status: PlaybackStatus,
) {
    if pending
        .as_ref()
        .is_some_and(|pending| !pending_drop_lyrics_matches(pending, current_source_key, status))
    {
        *pending = None;
    }
}

fn take_pending_drop_lyrics_state(
    pending: &mut Option<PendingDropLyrics>,
    initialized_key: &str,
    current_source_key: Option<&str>,
    status: PlaybackStatus,
) -> Option<PathBuf> {
    if !pending
        .as_ref()
        .is_some_and(|pending| pending.source_key == initialized_key)
    {
        return None;
    }
    if !pending
        .as_ref()
        .is_some_and(|pending| pending_drop_lyrics_matches(pending, current_source_key, status))
    {
        *pending = None;
        return None;
    }
    pending.take().map(|pending| pending.path)
}

fn transcript_tracking_enabled(sidebar_visible: bool, tab: SidebarTab) -> bool {
    sidebar_visible && tab == SidebarTab::Transcript
}

fn is_lyrics_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lrc"))
}

/// Target repeat mode for MPRIS `SetShuffle`. Turning shuffle off returns to
/// `RepeatMode::Off` rather than `RepeatAll`.
fn shuffle_repeat_target(current: RepeatMode, shuffle: bool) -> Option<RepeatMode> {
    if shuffle {
        (current != RepeatMode::Shuffle).then_some(RepeatMode::Shuffle)
    } else {
        (current == RepeatMode::Shuffle).then_some(RepeatMode::Off)
    }
}

/// Target repeat mode for MPRIS `SetLoopStatus`. MPRIS reports Shuffle as
/// `LoopStatus::None` plus `Shuffle=true`, so setting `None` must preserve an
/// active Shuffle mode instead of clearing it.
fn loop_status_repeat_target(current: RepeatMode, status: PlatformLoopStatus) -> RepeatMode {
    match status {
        PlatformLoopStatus::None if current == RepeatMode::Shuffle => RepeatMode::Shuffle,
        PlatformLoopStatus::None => RepeatMode::Off,
        PlatformLoopStatus::Track => RepeatMode::RepeatOne,
        PlatformLoopStatus::Playlist => RepeatMode::RepeatAll,
    }
}

/// Prefer the range-specific CUE track title over backing-file tags, keeping
/// embedded metadata first for ordinary files.
fn notification_title(
    metadata_title: Option<&str>,
    snapshot: &lumina_core::PlayerSnapshot,
) -> String {
    let metadata_title = metadata_title
        .map(str::trim)
        .filter(|title| !title.is_empty());
    let snapshot_title = snapshot.title.trim();
    let title = if snapshot.has_track_range() && !snapshot_title.is_empty() {
        Some(snapshot_title)
    } else {
        metadata_title.or_else(|| (!snapshot_title.is_empty()).then_some(snapshot_title))
    };
    title
        .map(str::to_string)
        .or_else(|| snapshot.source.as_ref().map(MediaSource::display_name))
        .unwrap_or_default()
}

fn clean_metadata_text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// Prefer embedded/local tags, falling back to backend-reported container or
/// ICY metadata from the snapshot. Empty values are treated as absent so
/// cleared metadata never leaks stale artist/album strings.
fn resolved_track_metadata<'a>(
    snapshot: &'a lumina_core::PlayerSnapshot,
    tag_artist: Option<&'a str>,
    tag_album: Option<&'a str>,
) -> (Option<&'a str>, Option<&'a str>) {
    let metadata = snapshot.metadata.as_ref();
    (
        clean_metadata_text(tag_artist)
            .or_else(|| clean_metadata_text(metadata.and_then(|meta| meta.artist.as_deref()))),
        clean_metadata_text(tag_album)
            .or_else(|| clean_metadata_text(metadata.and_then(|meta| meta.album.as_deref()))),
    )
}

/// Notify once per track identity so gapless same-source CUE switches with
/// identical titles still trigger a track-change notification.
fn notification_key(snapshot: &lumina_core::PlayerSnapshot, title: &str) -> Option<String> {
    let metadata = snapshot.metadata.as_ref();
    let artist = metadata
        .and_then(|meta| meta.artist.as_deref())
        .map(str::trim)
        .unwrap_or_default();
    let album = metadata
        .and_then(|meta| meta.album.as_deref())
        .map(str::trim)
        .unwrap_or_default();
    snapshot.source.as_ref().map(|source| {
        format!(
            "{}\0{}\0{}\0{}\0{}",
            source.storage_uri(),
            title,
            artist,
            album,
            lumina_platform::snapshot_track_identity(snapshot)
        )
    })
}

/// Track-change notifications wait until media loading finished (stable title)
/// and, for local audio, until metadata extraction finished so artist/album
/// are available and no filename-only duplicate notification is sent.
fn notification_is_ready(
    status: PlaybackStatus,
    audio_only: bool,
    has_local_audio: bool,
    metadata_loaded: bool,
) -> bool {
    status != PlaybackStatus::Loading && (!(audio_only && has_local_audio) || metadata_loaded)
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    a == b || a.starts_with(b) || b.starts_with(a)
}

/// Return every monitored folder whose root equals or overlaps the changed
/// path, so nested/overlapping roots rescan together after watcher events.
pub(crate) fn matching_library_folder_ids(
    folders: &[LibraryFolder],
    changed: &Path,
    canonical: &Path,
) -> Vec<i64> {
    folders
        .iter()
        .filter(|folder| {
            let folder_path = Path::new(&folder.path);
            paths_overlap(folder_path, changed) || paths_overlap(folder_path, canonical)
        })
        .map(|folder| folder.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_audio_view_loads_are_discarded_and_edit_tags_preserved() {
        // Track switch or reload token change rejects the whole result.
        assert!(audio_load_is_current(Some("track-a"), 2, "track-a", 2));
        assert!(!audio_load_is_current(Some("track-b"), 2, "track-a", 2));
        assert!(!audio_load_is_current(Some("track-a"), 3, "track-a", 2));
        assert!(!audio_load_is_current(None, 2, "track-a", 2));

        // Edit-tags bumps the metadata revision (stale load must not clobber
        // edited tags/artwork) without invalidating in-flight lyric loading.
        let load_metadata_revision = 1;
        let load_lyrics_revision = 1;
        let current_metadata_revision = 2;
        let current_lyrics_revision = 1;
        assert!(!audio_metadata_load_is_current(
            current_metadata_revision,
            load_metadata_revision
        ));
        assert!(audio_lyrics_load_is_current(
            current_lyrics_revision,
            load_lyrics_revision
        ));
    }

    #[test]
    fn fullscreen_pump_sync_preserves_window_bounds_and_autohides_chrome() {
        assert!(mini_player_entry_exits_fullscreen(true));
        assert!(!mini_player_entry_exits_fullscreen(false));

        let normal = Size::new(px(1280.), px(720.));
        let mini = Size::new(px(480.), px(270.));
        assert!(
            shutdown_window_size(true, false, None, normal).is_none(),
            "shutting down fullscreen must not save the monitor-sized bounds"
        );
        let saved = shutdown_window_size(false, false, Some(mini), normal).unwrap();
        assert_eq!(saved.width.as_f32(), 1280.0);
        assert_eq!(saved.height.as_f32(), 720.0);
        let mini_saved = shutdown_window_size(false, true, Some(mini), normal).unwrap();
        assert_eq!(mini_saved.width.as_f32(), 480.0);
        assert_eq!(mini_saved.height.as_f32(), 270.0);
        assert!(shutdown_window_size(false, true, None, normal).is_none());

        let base = HudAutoHideState {
            controls_visible: true,
            has_source: true,
            pointer_over_chrome: false,
            overlay_open: false,
            dragging: false,
            idle: Duration::from_millis(2500),
            threshold: Duration::from_millis(2500),
        };
        assert!(controls_should_auto_hide(base));
        assert!(!controls_should_auto_hide(HudAutoHideState {
            idle: Duration::from_millis(2499),
            ..base
        }));
        // Fullscreen relies on the same helper; hovering the title bar keeps
        // chrome visible, while open overlays and drags also prevent hiding.
        assert!(!controls_should_auto_hide(HudAutoHideState {
            pointer_over_chrome: true,
            ..base
        }));
        assert!(!controls_should_auto_hide(HudAutoHideState {
            overlay_open: true,
            ..base
        }));
        assert!(!controls_should_auto_hide(HudAutoHideState {
            dragging: true,
            ..base
        }));
        assert!(!controls_should_auto_hide(HudAutoHideState {
            has_source: false,
            ..base
        }));
        assert!(!controls_should_auto_hide(HudAutoHideState {
            controls_visible: false,
            ..base
        }));
    }

    #[test]
    fn non_local_audio_stream_reloads_query_cached_lyrics() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "lumina-stream-lyrics-test-{}-{nonce}",
            std::process::id()
        ));
        let cache_dir = root.join("lyrics-cache");
        let plain_dir = cache_dir.join("plain");
        std::fs::create_dir_all(&plain_dir).unwrap();

        let snapshot = lumina_core::PlayerSnapshot {
            source: Some(MediaSource::Uri(
                "https://example.com/radio/live.mp3".into(),
            )),
            title: "Live Song".into(),
            metadata: Some(lumina_core::MediaMetadata {
                title: "Live Song".into(),
                has_audio: true,
                ..lumina_core::MediaMetadata::default()
            }),
            ..lumina_core::PlayerSnapshot::default()
        };
        assert!(
            snapshot
                .source
                .as_ref()
                .and_then(MediaSource::local_path)
                .is_none()
        );
        let key = actions::lyrics_query_cache_key(&snapshot, None, None)
            .expect("streams use a query-keyed lyrics cache");
        let (target, save_title, save_artist) =
            actions::plain_lyrics_save_target(&snapshot, None, None);
        assert!(target.is_none());
        assert_eq!(key, (save_title, save_artist));
        assert_eq!(key, ("Live Song".to_string(), String::new()));

        let plain_path = lumina_core::lyrics_online::plain_lyrics_cache_path_for_query_in(
            &plain_dir, &key.0, &key.1,
        );
        std::fs::write(&plain_path, "Plain stream line").unwrap();
        let plain = load_query_cached_lyrics(&cache_dir, &plain_dir, &key.0, &key.1)
            .expect("saved plain stream lyrics reload");
        assert!(!plain.synced);
        assert_eq!(plain.lines[0].text, "Plain stream line");
        assert_eq!(plain.source_path.as_deref(), Some(plain_path.as_path()));

        let synced_path =
            lumina_core::lyrics_online::lyrics_cache_path_for_query_in(&cache_dir, &key.0, &key.1);
        std::fs::write(&synced_path, "[00:01.00]Synced stream line").unwrap();
        let synced = load_query_cached_lyrics(&cache_dir, &plain_dir, &key.0, &key.1)
            .expect("synced stream lyrics reload");
        assert!(synced.synced);
        assert_eq!(synced.lines[0].text, "Synced stream line");
        assert_eq!(synced.source_path.as_deref(), Some(synced_path.as_path()));

        let _ = std::fs::remove_dir_all(&root);
    }

    fn folder(id: i64, path: &str) -> LibraryFolder {
        LibraryFolder {
            id,
            path: path.to_string(),
            added_at: 0,
            last_scanned_at: None,
            item_count: 0,
        }
    }

    #[test]
    fn matching_library_folder_ids_include_nested_and_parent_roots() {
        let folders = vec![
            folder(1, "/media"),
            folder(2, "/media/movies"),
            folder(3, "/music"),
        ];
        let ids = matching_library_folder_ids(
            &folders,
            Path::new("/media/movies"),
            Path::new("/media/movies"),
        );
        assert_eq!(ids, vec![1, 2]);
        let outer_event =
            matching_library_folder_ids(&folders, Path::new("/media"), Path::new("/media"));
        assert_eq!(outer_event, vec![1, 2]);
        let inner_child = matching_library_folder_ids(
            &folders,
            Path::new("/media/movies/album"),
            Path::new("/media/movies/album"),
        );
        assert_eq!(inner_child, vec![1, 2]);
    }

    #[test]
    fn transcript_tracking_requires_visible_transcript_tab() {
        assert!(transcript_tracking_enabled(true, SidebarTab::Transcript));
        assert!(!transcript_tracking_enabled(false, SidebarTab::Transcript));
        assert!(!transcript_tracking_enabled(true, SidebarTab::History));
    }

    #[test]
    fn active_transcript_row_maps_filtered_large_lists_and_empty_states() {
        use crate::transcript_panel::TranscriptSearchCache;

        let document = lumina_core::SubtitleDocument {
            format: lumina_core::SubtitleFormat::Srt,
            cues: (0..2_500)
                .map(|index| lumina_core::SubtitleCue {
                    start_secs: index as f64,
                    end_secs: index as f64 + 1.0,
                    text: if index % 100 == 0 {
                        format!("marker cue {index}")
                    } else {
                        format!("plain cue {index}")
                    },
                })
                .collect(),
        };
        let mut cache = TranscriptSearchCache::default();
        assert_eq!(
            cache.active_row_index(&document, 1, "", 1_500.5),
            Some(1_500)
        );
        assert_eq!(
            cache.active_row_index(&document, 1, "   ", 1_500.5),
            Some(1_500)
        );
        assert_eq!(
            cache.active_row_index(&document, 1, "marker", 1_500.5),
            Some(15)
        );
        assert_eq!(
            cache.active_row_index(&document, 1, "plain cue 50", 50.5),
            Some(0)
        );
        assert_eq!(cache.active_row_index(&document, 1, "marker", 50.5), None);
        assert_eq!(
            cache.active_row_index(&document, 1, "not-present", 1_500.5),
            None
        );
        assert_eq!(cache.active_row_index(&document, 1, "", 2_500.5), None);

        let empty = lumina_core::SubtitleDocument {
            format: lumina_core::SubtitleFormat::Srt,
            cues: Vec::new(),
        };
        assert_eq!(cache.active_row_index(&empty, 2, "", 0.0), None);
    }

    #[test]
    fn dropped_lrc_files_are_classified_as_lyrics_not_media() {
        assert!(is_lyrics_path(Path::new("/music/song.lrc")));
        assert!(is_lyrics_path(Path::new("/music/SONG.LRC")));
        assert!(!is_lyrics_path(Path::new("/music/song.flac")));
        assert!(!is_lyrics_path(Path::new("/music/lrc")));
    }

    #[test]
    fn single_audio_and_manual_lrc_drop_binds_pending_lyric() {
        let media = PathBuf::from("/music/track.flac");
        let lyrics = PathBuf::from("/lyrics/custom-name.lrc");
        let pair = pair_drop_lyrics(
            std::slice::from_ref(&media),
            &[],
            &[],
            std::slice::from_ref(&lyrics),
        )
        .expect("single audio + single lrc should pair");
        assert_eq!(pair.media_path, media);
        assert_eq!(pair.lyrics_path, lyrics);

        let pending = PendingDropLyrics {
            source_key: drop_lyric_target_key(&pair.media_path),
            path: pair.lyrics_path.clone(),
        };
        assert_eq!(
            pending.source_key,
            MediaSource::LocalPath(media.clone()).storage_uri()
        );
        assert_ne!(
            pending.source_key,
            MediaSource::LocalPath(lyrics).storage_uri()
        );
    }

    #[test]
    fn ambiguous_or_non_audio_drops_do_not_bind_lyrics() {
        let audio_a = PathBuf::from("/music/a.flac");
        let audio_b = PathBuf::from("/music/b.mp3");
        let video = PathBuf::from("/video/movie.mp4");
        let cue = PathBuf::from("/music/album.cue");
        let lrc_a = PathBuf::from("/music/manual.lrc");
        let lrc_b = PathBuf::from("/music/other.lrc");
        let dir = PathBuf::from("/music/folder");
        let playlist = PathBuf::from("/music/list.m3u");

        let audio_a_slice = std::slice::from_ref(&audio_a);
        let lrc_a_slice = std::slice::from_ref(&lrc_a);
        assert!(pair_drop_lyrics(&[audio_a.clone(), audio_b], &[], &[], lrc_a_slice).is_none());
        assert!(pair_drop_lyrics(audio_a_slice, &[], &[], &[lrc_a.clone(), lrc_b]).is_none());
        assert!(pair_drop_lyrics(audio_a_slice, &[dir], &[], lrc_a_slice).is_none());
        assert!(pair_drop_lyrics(audio_a_slice, &[], &[playlist], lrc_a_slice).is_none());
        assert!(pair_drop_lyrics(&[video], &[], &[], lrc_a_slice).is_none());
        assert!(pair_drop_lyrics(&[cue], &[], &[], lrc_a_slice).is_none());
        assert!(pair_drop_lyrics(audio_a_slice, &[], &[], &[]).is_none());
    }

    #[test]
    fn pending_drop_lyric_waits_for_audio_initialization_and_invalidates() {
        let media = PathBuf::from("/music/track.flac");
        let lyrics = PathBuf::from("/lyrics/custom-name.lrc");
        let pair = pair_drop_lyrics(
            std::slice::from_ref(&media),
            &[],
            &[],
            std::slice::from_ref(&lyrics),
        )
        .unwrap();
        let pending = PendingDropLyrics {
            source_key: drop_lyric_target_key(&pair.media_path),
            path: pair.lyrics_path,
        };
        let key = pending.source_key.clone();

        // Initialization of another source must not consume the pending lyric.
        let mut slot = Some(pending.clone());
        assert_eq!(
            take_pending_drop_lyrics_state(
                &mut slot,
                "/music/other.flac",
                Some(&key),
                PlaybackStatus::Loading,
            ),
            None
        );
        assert_eq!(slot.as_ref(), Some(&pending));

        // The matched audio initialization consumes it after sidecar/embedded
        // results would have run, so the manual lyric wins.
        assert_eq!(
            take_pending_drop_lyrics_state(&mut slot, &key, Some(&key), PlaybackStatus::Playing,),
            Some(pending.path.clone())
        );
        assert!(slot.is_none());

        // Stop invalidates.
        let mut slot = Some(pending.clone());
        prune_pending_drop_lyrics_state(&mut slot, Some(&key), PlaybackStatus::Stopped);
        assert!(slot.is_none());

        // Track switch invalidates.
        let mut slot = Some(pending.clone());
        prune_pending_drop_lyrics_state(
            &mut slot,
            Some("/music/next.flac"),
            PlaybackStatus::Playing,
        );
        assert!(slot.is_none());

        // Still loading or paused on the bound source keeps it.
        let mut slot = Some(pending.clone());
        prune_pending_drop_lyrics_state(&mut slot, Some(&key), PlaybackStatus::Loading);
        assert_eq!(slot.as_ref(), Some(&pending));
        prune_pending_drop_lyrics_state(&mut slot, Some(&key), PlaybackStatus::Paused);
        assert_eq!(slot.as_ref(), Some(&pending));

        // A stale completion for the bound key but a switched source clears it.
        assert_eq!(
            take_pending_drop_lyrics_state(
                &mut slot,
                &key,
                Some("/music/next.flac"),
                PlaybackStatus::Playing,
            ),
            None
        );
        assert!(slot.is_none());
    }

    struct OpenPathsTestBackend {
        commands: crossbeam_channel::Sender<lumina_core::PlaybackCommand>,
        events: crossbeam_channel::Receiver<lumina_core::PlaybackEvent>,
        capabilities: lumina_core::PlaybackCapabilities,
    }

    impl lumina_core::PlaybackBackend for OpenPathsTestBackend {
        fn send_command(
            &self,
            cmd: lumina_core::PlaybackCommand,
        ) -> Result<(), lumina_core::CoreError> {
            self.commands
                .send(cmd)
                .map_err(|err| lumina_core::CoreError::Backend(err.to_string()))
        }

        fn subscribe_events(&self) -> crossbeam_channel::Receiver<lumina_core::PlaybackEvent> {
            self.events.clone()
        }

        fn shutdown(&self) {}

        fn capabilities(&self) -> lumina_core::PlaybackCapabilities {
            self.capabilities.clone()
        }
    }

    fn open_paths_test_controller() -> (
        lumina_core::PlaybackController,
        crossbeam_channel::Receiver<lumina_core::PlaybackCommand>,
    ) {
        open_paths_test_controller_with_capabilities(lumina_core::PlaybackCapabilities::default())
    }

    fn open_paths_test_controller_with_capabilities(
        capabilities: lumina_core::PlaybackCapabilities,
    ) -> (
        lumina_core::PlaybackController,
        crossbeam_channel::Receiver<lumina_core::PlaybackCommand>,
    ) {
        let db = lumina_core::LibraryDb::open_in_memory().unwrap();
        let (command_tx, commands) = crossbeam_channel::unbounded();
        let (_event_tx, events) = crossbeam_channel::unbounded();
        let backend = std::sync::Arc::new(OpenPathsTestBackend {
            commands: command_tx,
            events,
            capabilities,
        });
        let controller =
            lumina_core::PlaybackController::new(backend, db, lumina_core::Config::default());
        (controller, commands)
    }

    fn open_paths_test_dir(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "lumina-open-paths-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn drain_open_path_commands(
        commands: &crossbeam_channel::Receiver<lumina_core::PlaybackCommand>,
    ) -> Vec<lumina_core::PlaybackCommand> {
        let mut out = Vec::new();
        while let Ok(command) = commands.try_recv() {
            out.push(command);
        }
        out
    }

    #[test]
    fn open_paths_routes_m3u_playlists_and_respects_enqueue_semantics() {
        let dir = open_paths_test_dir("m3u");
        let media_a = dir.join("a.mp3");
        let media_b = dir.join("b.mp3");
        let media_c = dir.join("c.mp3");
        let first = dir.join("first.m3u");
        let second = dir.join("second.m3u");
        std::fs::write(
            &first,
            format!(
                "{}\n{}\n",
                media_a.to_string_lossy(),
                media_b.to_string_lossy()
            ),
        )
        .unwrap();
        std::fs::write(&second, format!("{}\n", media_c.to_string_lossy())).unwrap();
        let first_arg = first.to_string_lossy().into_owned();
        let second_arg = second.to_string_lossy().into_owned();
        let (mut controller, _commands) = open_paths_test_controller();

        let route = route_open_paths(&mut controller, std::slice::from_ref(&first_arg), false);
        assert!(!route.events.is_empty());
        assert_eq!(controller.playlist().len(), 2);
        assert_eq!(
            controller.playlist().items()[0].source,
            MediaSource::LocalPath(media_a.clone())
        );
        assert_eq!(
            controller.playlist().items()[1].source,
            MediaSource::LocalPath(media_b.clone())
        );

        // First non-enqueued playlist behaves like open; a second playlist in
        // the same batch appends like drag-and-drop.
        let route = route_open_paths(
            &mut controller,
            &[first_arg.clone(), second_arg.clone()],
            false,
        );
        assert!(!route.events.is_empty());
        assert_eq!(controller.playlist().len(), 3);
        assert_eq!(
            controller.playlist().items()[2].source,
            MediaSource::LocalPath(media_c.clone())
        );

        // Explicit enqueue appends the playlist instead of replacing the queue.
        let route = route_open_paths(&mut controller, &[second_arg], true);
        assert!(!route.events.is_empty());
        assert_eq!(controller.playlist().len(), 4);
        assert_eq!(
            controller.playlist().items()[3].source,
            MediaSource::LocalPath(media_c.clone())
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_paths_attaches_standalone_subtitles_only_when_media_is_active() {
        let dir = open_paths_test_dir("subtitle");
        let media = dir.join("movie.mp4");
        let subtitle = dir.join("track.srt");
        std::fs::write(&media, b"").unwrap();
        std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:01,000\nHi\n").unwrap();
        let media_arg = media.to_string_lossy().into_owned();
        let subtitle_arg = subtitle.to_string_lossy().into_owned();
        let canonical_subtitle = std::fs::canonicalize(&subtitle).unwrap();
        let (mut controller, commands) = open_paths_test_controller();

        // Standalone subtitle without any active media mirrors drag-and-drop.
        let route = route_open_paths(&mut controller, std::slice::from_ref(&subtitle_arg), false);
        assert!(
            route
                .events
                .contains(&ControllerEvent::Osd(OsdMessage::OpenMediaBeforeSubtitles))
        );
        assert!(
            !drain_open_path_commands(&commands)
                .iter()
                .any(|command| matches!(
                    command,
                    lumina_core::PlaybackCommand::AddExternalSubtitle(_)
                ))
        );

        route_open_paths(&mut controller, std::slice::from_ref(&media_arg), false);
        assert!(controller.snapshot().source.is_some());
        let _ = drain_open_path_commands(&commands);

        // With media active, a standalone subtitle path attaches as external subtitle.
        let route = route_open_paths(&mut controller, std::slice::from_ref(&subtitle_arg), false);
        assert!(route.events.iter().any(|event| matches!(
            event,
            ControllerEvent::Osd(OsdMessage::SubtitleLoaded(name)) if name == "track.srt"
        )));
        let commands = drain_open_path_commands(&commands);
        assert!(commands.iter().any(|command| matches!(
            command,
            lumina_core::PlaybackCommand::AddExternalSubtitle(path) if path == &canonical_subtitle
        )));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_paths_mixed_media_and_subtitle_defers_subtitle_until_media_load() {
        let dir = open_paths_test_dir("mixed");
        let media = dir.join("movie.mkv");
        let subtitle = dir.join("track.srt");
        std::fs::write(&media, b"").unwrap();
        std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:01,000\nHi\n").unwrap();
        let media_arg = media.to_string_lossy().into_owned();
        let subtitle_arg = subtitle.to_string_lossy().into_owned();
        let canonical_subtitle = std::fs::canonicalize(&subtitle).unwrap();
        let (mut controller, commands) = open_paths_test_controller();

        let route = route_open_paths(&mut controller, &[media_arg, subtitle_arg], false);
        assert!(controller.snapshot().source.is_some());
        assert_eq!(controller.playlist().len(), 1);
        assert!(
            !route
                .events
                .contains(&ControllerEvent::Osd(OsdMessage::OpenMediaBeforeSubtitles))
        );
        assert!(
            !drain_open_path_commands(&commands)
                .iter()
                .any(|command| matches!(
                    command,
                    lumina_core::PlaybackCommand::AddExternalSubtitle(_)
                ))
        );

        controller.handle_backend_event(lumina_core::PlaybackEvent::MediaLoaded(
            lumina_core::MediaMetadata {
                title: "movie.mkv".into(),
                duration_secs: 10.0,
                has_video: true,
                has_audio: true,
                ..lumina_core::MediaMetadata::default()
            },
        ));
        let commands = drain_open_path_commands(&commands);
        assert!(commands.iter().any(|command| matches!(
            command,
            lumina_core::PlaybackCommand::AddExternalSubtitle(path) if path == &canonical_subtitle
        )));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_paths_ignores_external_subtitles_without_backend_support() {
        let dir = open_paths_test_dir("subtitle-unsupported");
        let media = dir.join("movie.mp4");
        let subtitle = dir.join("track.srt");
        std::fs::write(&media, b"").unwrap();
        std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:01,000\nHi\n").unwrap();
        let media_arg = media.to_string_lossy().into_owned();
        let subtitle_arg = subtitle.to_string_lossy().into_owned();
        let mut capabilities = lumina_core::PlaybackCapabilities::default();
        capabilities
            .features
            .retain(|feature| *feature != lumina_core::BackendFeature::ExternalSubtitles);
        let (mut controller, commands) = open_paths_test_controller_with_capabilities(capabilities);

        // Mixed media + subtitle open keeps the media load but does not queue
        // or report an unsupported external subtitle attachment.
        let route = route_open_paths(&mut controller, &[media_arg, subtitle_arg.clone()], false);
        assert!(route.ignored_subtitles);
        assert!(controller.snapshot().source.is_some());
        assert!(
            !route
                .events
                .iter()
                .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::SubtitleLoaded(_))))
        );
        assert!(
            !drain_open_path_commands(&commands)
                .iter()
                .any(|command| matches!(
                    command,
                    lumina_core::PlaybackCommand::AddExternalSubtitle(_)
                ))
        );

        // A standalone subtitle path with active media is ignored and flagged.
        let route = route_open_paths(&mut controller, std::slice::from_ref(&subtitle_arg), false);
        assert!(route.ignored_subtitles);
        assert!(route.events.is_empty());
        assert!(
            !drain_open_path_commands(&commands)
                .iter()
                .any(|command| matches!(
                    command,
                    lumina_core::PlaybackCommand::AddExternalSubtitle(_)
                ))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mpris_set_shuffle_false_turns_shuffle_off_to_repeat_off() {
        assert_eq!(
            shuffle_repeat_target(RepeatMode::Shuffle, false),
            Some(RepeatMode::Off)
        );
        assert_eq!(shuffle_repeat_target(RepeatMode::Off, false), None);
        assert_eq!(
            shuffle_repeat_target(RepeatMode::RepeatAll, true),
            Some(RepeatMode::Shuffle)
        );
        assert_eq!(shuffle_repeat_target(RepeatMode::Shuffle, true), None);
    }

    #[test]
    fn mpris_set_loop_status_none_preserves_shuffle_mode() {
        assert_eq!(
            loop_status_repeat_target(RepeatMode::Shuffle, PlatformLoopStatus::None),
            RepeatMode::Shuffle
        );
        assert_eq!(
            loop_status_repeat_target(RepeatMode::RepeatAll, PlatformLoopStatus::None),
            RepeatMode::Off
        );
        assert_eq!(
            loop_status_repeat_target(RepeatMode::RepeatOne, PlatformLoopStatus::None),
            RepeatMode::Off
        );
        assert_eq!(
            loop_status_repeat_target(RepeatMode::Off, PlatformLoopStatus::None),
            RepeatMode::Off
        );
        assert_eq!(
            loop_status_repeat_target(RepeatMode::Shuffle, PlatformLoopStatus::Track),
            RepeatMode::RepeatOne
        );
        assert_eq!(
            loop_status_repeat_target(RepeatMode::Shuffle, PlatformLoopStatus::Playlist),
            RepeatMode::RepeatAll
        );
    }

    #[test]
    fn clearing_seek_hover_resets_request_key_even_when_seek_hover_existed() {
        let key = ("file:///video.mp4".to_string(), 2u64);
        let mut seek_hover = Some(SeekHover {
            fraction: 0.5,
            position_secs: 3.0,
            absolute_position_secs: 3.0,
        });
        let mut request_key = Some(key.clone());
        let mut thumbnail_key = Some(key.clone());

        assert!(clear_seek_hover_state(
            &mut seek_hover,
            &mut request_key,
            &mut thumbnail_key
        ));
        assert!(seek_hover.is_none());
        assert!(request_key.is_none());
        assert!(thumbnail_key.is_none());
        assert_ne!(request_key.as_ref(), Some(&key));

        assert!(!clear_seek_hover_state(
            &mut seek_hover,
            &mut request_key,
            &mut thumbnail_key
        ));

        // A stale request key alone is still reported as state to clear.
        request_key = Some(key);
        assert!(clear_seek_hover_state(
            &mut seek_hover,
            &mut request_key,
            &mut thumbnail_key
        ));
        assert!(request_key.is_none());
    }

    #[test]
    fn removing_selected_last_tag_clears_stale_tag_filter() {
        let mut selected = Some("Road".to_string());
        clear_unavailable_selected_tag(&mut selected, &["Action".to_string(), "Chill".to_string()]);
        assert_eq!(selected, None);

        let mut selected = Some("Road".to_string());
        clear_unavailable_selected_tag(&mut selected, &["Road".to_string()]);
        assert_eq!(selected.as_deref(), Some("Road"));

        let mut selected = Some("Road".to_string());
        clear_unavailable_selected_tag(&mut selected, &[]);
        assert_eq!(selected, None);

        let mut selected = None;
        clear_unavailable_selected_tag(&mut selected, &[]);
        assert_eq!(selected, None);
    }

    #[test]
    fn library_page_counts_track_sql_total_against_loaded_items() {
        assert_eq!(library_page_counts(3, 2), (3, true));
        assert_eq!(library_page_counts(3, 3), (3, false));
        // All SQL rows are loaded, so a smaller in-memory filtered list must
        // not keep "Load more" visible forever.
        assert_eq!(library_page_counts(2, 2), (2, false));
        assert_eq!(library_page_counts(0, 1), (1, false));
    }

    #[test]
    fn snapshot_metadata_supplies_stream_and_video_artist_album_fallbacks() {
        let mut snapshot = lumina_core::PlayerSnapshot {
            metadata: Some(lumina_core::MediaMetadata {
                title: "Live Song".into(),
                artist: Some("Radio Artist".into()),
                album: Some("Radio Album".into()),
                ..lumina_core::MediaMetadata::default()
            }),
            ..lumina_core::PlayerSnapshot::default()
        };
        assert_eq!(
            resolved_track_metadata(&snapshot, None, None),
            (Some("Radio Artist"), Some("Radio Album"))
        );
        assert_eq!(
            resolved_track_metadata(&snapshot, Some("Tag Artist"), None),
            (Some("Tag Artist"), Some("Radio Album"))
        );
        assert_eq!(
            resolved_track_metadata(&snapshot, Some("  "), Some("")),
            (Some("Radio Artist"), Some("Radio Album"))
        );

        // Clearing live metadata clears the resolved artist/album as well.
        let metadata = snapshot.metadata.as_mut().unwrap();
        metadata.artist = None;
        metadata.album = Some("   ".into());
        assert_eq!(resolved_track_metadata(&snapshot, None, None), (None, None));
    }

    #[test]
    fn notifications_wait_for_stable_title_and_local_audio_metadata() {
        assert!(!notification_is_ready(
            PlaybackStatus::Loading,
            false,
            false,
            true
        ));
        assert!(!notification_is_ready(
            PlaybackStatus::Playing,
            true,
            true,
            false
        ));
        assert!(notification_is_ready(
            PlaybackStatus::Playing,
            true,
            true,
            true
        ));
        assert!(notification_is_ready(
            PlaybackStatus::Playing,
            false,
            false,
            false
        ));
        assert!(notification_is_ready(
            PlaybackStatus::Playing,
            true,
            false,
            false
        ));
    }

    #[test]
    fn notifications_prefer_cue_track_titles_and_track_identity_keys() {
        let track_a = lumina_core::PlayerSnapshot {
            title: "Track One".into(),
            source: Some(lumina_core::MediaSource::Uri(
                "file:///music/album.flac".into(),
            )),
            track_range_start: Some(0.0),
            track_range_end: Some(60.0),
            ..lumina_core::PlayerSnapshot::default()
        };
        let track_b = lumina_core::PlayerSnapshot {
            title: "Track Two".into(),
            source: track_a.source.clone(),
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            ..track_a.clone()
        };
        assert_eq!(
            notification_title(Some("Backing Album"), &track_a),
            "Track One"
        );
        assert_eq!(
            notification_title(Some("Backing Album"), &track_b),
            "Track Two"
        );
        assert_eq!(notification_title(None, &track_b), "Track Two");
        let same_title_b = lumina_core::PlayerSnapshot {
            title: "Track One".into(),
            ..track_b.clone()
        };
        let key_a = notification_key(&track_a, "Track One");
        let key_b = notification_key(&same_title_b, "Track One");
        assert!(key_a.is_some());
        assert_ne!(key_a, key_b);
        assert_eq!(key_a, notification_key(&track_a, "Track One"));

        let ordinary = lumina_core::PlayerSnapshot {
            title: "Snapshot Title".into(),
            source: Some(lumina_core::MediaSource::Uri(
                "https://example.com/song.flac".into(),
            )),
            ..lumina_core::PlayerSnapshot::default()
        };
        assert_eq!(
            notification_title(Some("Tagged Title"), &ordinary),
            "Tagged Title"
        );
        assert_eq!(notification_title(None, &ordinary), "Snapshot Title");
        assert_eq!(
            notification_title(None, &lumina_core::PlayerSnapshot::default()),
            ""
        );
    }

    #[test]
    fn scan_result_success_is_only_reported_when_library_changed() {
        assert!(library_scan_events_succeeded(&[
            ControllerEvent::LibraryChanged,
            ControllerEvent::Osd(OsdMessage::LibraryScanComplete(1)),
        ]));
        assert!(!library_scan_events_succeeded(&[ControllerEvent::Osd(
            OsdMessage::LibraryScanFailed("boom".into())
        ),]));
    }

    #[test]
    fn relative_seek_bar_and_hover_keep_absolute_thumbnail_coordinates() {
        let snapshot = lumina_core::PlayerSnapshot {
            position: 75.0,
            duration: 240.0,
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            ..lumina_core::PlayerSnapshot::default()
        };
        assert_eq!(preview_displayed_position(&snapshot, None), 15.0);
        assert_eq!(preview_displayed_position(&snapshot, Some(0.5)), 30.0);
        assert_eq!(preview_displayed_position(&snapshot, Some(2.0)), 60.0);

        let hover = seek_hover_for_fraction(&snapshot, 0.5).unwrap();
        assert_eq!(hover.position_secs, 30.0);
        assert_eq!(hover.absolute_position_secs, 90.0);
        assert_eq!(
            thumbnail_bucket_secs(hover.absolute_position_secs, snapshot.duration),
            90
        );
        assert_ne!(
            thumbnail_bucket_secs(hover.absolute_position_secs, snapshot.duration),
            thumbnail_bucket_secs(hover.position_secs, snapshot.duration)
        );

        assert_eq!(slider_seek_target_secs(&snapshot, 500.0), Some(30.0));
        assert_eq!(slider_seek_target_secs(&snapshot, 1000.0), Some(60.0));
        let mpris_relative_secs = 30_000_000_f64 / 1_000_000.0;
        assert_eq!(
            snapshot.display_to_absolute_position(mpris_relative_secs),
            90.0
        );

        let ordinary = lumina_core::PlayerSnapshot {
            position: 30.0,
            duration: 120.0,
            ..lumina_core::PlayerSnapshot::default()
        };
        assert_eq!(preview_displayed_position(&ordinary, None), 30.0);
        let ordinary_hover = seek_hover_for_fraction(&ordinary, 0.5).unwrap();
        assert_eq!(ordinary_hover.position_secs, 60.0);
        assert_eq!(ordinary_hover.absolute_position_secs, 60.0);
        assert_eq!(slider_seek_target_secs(&ordinary, 250.0), Some(30.0));

        assert!(seek_hover_for_fraction(&lumina_core::PlayerSnapshot::default(), 0.5).is_none());
        assert_eq!(
            slider_seek_target_secs(&lumina_core::PlayerSnapshot::default(), 500.0),
            None
        );
        assert_eq!(
            preview_displayed_position(&lumina_core::PlayerSnapshot::default(), Some(0.5)),
            0.0
        );
    }
}
