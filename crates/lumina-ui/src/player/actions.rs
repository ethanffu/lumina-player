use super::*;

impl PlayerView {
    pub(crate) fn toggle_mini_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_mode {
            self.exit_mini_player(window, cx);
        } else {
            self.enter_mini_player(window, cx);
        }
    }

    pub(crate) fn show_controls(&mut self, cx: &mut Context<Self>) {
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn on_mouse_activity(&mut self, cx: &mut Context<Self>) {
        self.last_mouse_activity = Instant::now();
        if !self.controls_visible {
            self.controls_visible = true;
            cx.notify();
        }
    }

    pub(crate) fn toggle_menu(&mut self, kind: MenuKind, cx: &mut Context<Self>) {
        self.context_menu = None;
        let opening = self.open_menu != Some(kind);
        self.open_menu = if opening { Some(kind) } else { None };
        if opening && kind == MenuKind::Audio {
            let _ = self.controller.refresh_audio_devices();
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn open_hud_menu(&mut self, kind: MenuKind, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.open_menu = Some(kind);
        if kind == MenuKind::Audio {
            let _ = self.controller.refresh_audio_devices();
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(super) fn on_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            return;
        }
        let delta_y = match event.delta {
            ScrollDelta::Lines(point) => point.y,
            ScrollDelta::Pixels(point) => point.y.as_f32() / 40.0,
        };
        if delta_y > 0.0 {
            let events = self
                .controller
                .adjust_volume(lumina_core::backend::VOLUME_STEP);
            self.apply_and_show(events, cx);
        } else if delta_y < 0.0 {
            let events = self
                .controller
                .adjust_volume(-lumina_core::backend::VOLUME_STEP);
            self.apply_and_show(events, cx);
        }
    }

    pub(super) fn on_stage_click(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let double_click = matches!(
            event,
            ClickEvent::Mouse(mouse) if mouse.down.click_count >= 2
        );
        if double_click {
            self.action_toggle_fullscreen(window, cx);
            return;
        }
        if self.context_menu.is_some() {
            self.context_menu = None;
            self.last_mouse_activity = Instant::now();
            cx.notify();
            return;
        }
        if self.open_menu.is_some() {
            self.open_menu = None;
            self.last_mouse_activity = Instant::now();
            cx.notify();
            return;
        }
        let events = self.controller.toggle_pause();
        self.apply_and_show(events, cx);
    }

    // ------------------------------------------------------------------
    // Controller event handling
    // ------------------------------------------------------------------

    /// Process controller notifications; returns true when a re-render is
    /// needed. Pure position ticks are ignored while the HUD is hidden and
    /// video is playing (new frames trigger their own repaint).
    pub(crate) fn apply_controller_events(
        &mut self,
        events: Vec<ControllerEvent>,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut state_changed = false;
        let mut forced = false;
        for event in events {
            match event {
                ControllerEvent::StateChanged => state_changed = true,
                ControllerEvent::PlaylistChanged => forced = true,
                ControllerEvent::HistoryChanged => {
                    self.history_dirty = true;
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::History {
                        self.reload_history(cx);
                        forced = true;
                    }
                }
                ControllerEvent::SavedPlaylistsChanged => {
                    self.saved_playlists_dirty = true;
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::Saved {
                        self.reload_saved_playlists(cx);
                        forced = true;
                    }
                }
                ControllerEvent::LibraryChanged => {
                    self.library_dirty = true;
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::Library {
                        self.reload_library(cx);
                        forced = true;
                    }
                }
                ControllerEvent::FavoritesChanged => {
                    self.favorites_dirty = true;
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::Favorites {
                        self.reload_favorites(cx);
                        forced = true;
                    }
                }
                ControllerEvent::Osd(message) | ControllerEvent::Notice(message) => {
                    self.osd.show(message, Instant::now());
                    forced = true;
                }
                ControllerEvent::SleepTimerTriggeredQuit => {
                    forced = true;
                }
                // --- Profiles & Workflow ---
                ControllerEvent::SleepTimerTriggeredSuspend => {
                    forced = true;
                    cx.spawn(async move |this, cx| {
                        let result = lumina_platform::power::suspend().await;
                        if let Err(err) = result {
                            let _ = this.update(cx, |this, cx| {
                                let message = this
                                    .locale
                                    .fmt(Key::PowerSuspendFailed, &[&err.to_string()]);
                                this.osd.show(message, Instant::now());
                                this.controls_visible = true;
                                this.last_mouse_activity = Instant::now();
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }
                ControllerEvent::SleepTimerTriggeredLockScreen => {
                    forced = true;
                    cx.spawn(async move |this, cx| {
                        let result = lumina_platform::power::lock_screen().await;
                        if let Err(err) = result {
                            let _ = this.update(cx, |this, cx| {
                                let message =
                                    this.locale.fmt(Key::PowerLockFailed, &[&err.to_string()]);
                                this.osd.show(message, Instant::now());
                                this.controls_visible = true;
                                this.last_mouse_activity = Instant::now();
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }
            }
        }
        if state_changed {
            let snapshot = self.controller.snapshot();
            let overlay_visible = self.controls_visible
                || self.show_stats
                || self.sidebar_visible
                || self.open_menu.is_some()
                || self.context_menu.is_some()
                || self.modal.is_some()
                || self.seek_dragging
                || self.volume_dragging
                || self.osd.message().is_some();
            let audio_mode = snapshot
                .metadata
                .as_ref()
                .map(|meta| !meta.has_video)
                .unwrap_or(true);
            if overlay_visible
                || audio_mode
                || snapshot.status != PlaybackStatus::Playing
                || self.current_frame.is_none()
            {
                forced = true;
            }
        }
        forced
    }

    pub(crate) fn apply_and_notify(
        &mut self,
        events: Vec<ControllerEvent>,
        cx: &mut Context<Self>,
    ) {
        if self.apply_controller_events(events, cx) {
            cx.notify();
        }
    }

    /// Apply events, reveal the HUD briefly and repaint (used by user actions).
    pub(crate) fn apply_and_show(&mut self, events: Vec<ControllerEvent>, cx: &mut Context<Self>) {
        let _ = self.apply_controller_events(events, cx);
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn toggle_always_on_top(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use lumina_platform::window::{AlwaysOnTopOutcome, set_always_on_top};
        let target = !self.always_on_top;
        match set_always_on_top(window, target) {
            AlwaysOnTopOutcome::Applied(applied) => {
                self.always_on_top = applied;
                let key = if applied {
                    Key::AlwaysOnTopOn
                } else {
                    Key::AlwaysOnTopOff
                };
                self.osd
                    .show(i18n::translate(self.locale, key), Instant::now());
            }
            AlwaysOnTopOutcome::WaylandCompositorManaged => {
                self.always_on_top = false;
                window.show_window_menu(gpui::point(px(24.), px(24.)));
                self.osd.show(
                    i18n::translate(self.locale, Key::WaylandPinHint),
                    Instant::now(),
                );
            }
            AlwaysOnTopOutcome::Unsupported(message) => {
                self.always_on_top = false;
                self.osd.show(
                    self.locale.fmt(Key::AlwaysOnTopUnavailable, &[&message]),
                    Instant::now(),
                );
            }
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn reload_history(&mut self, cx: &mut Context<Self>) {
        self.history = self.controller.history(200);
        self.history_dirty = false;
        let _ = cx;
    }

    pub(crate) fn reload_saved_playlists(&mut self, _cx: &mut Context<Self>) {
        self.saved_playlists = self.controller.saved_playlists();
        self.saved_playlists_dirty = false;
        if let Some(id) = self.expanded_playlist {
            if self
                .saved_playlists
                .iter()
                .any(|playlist| playlist.id == id)
            {
                self.expanded_playlist_items = self.controller.saved_playlist_items(id);
            } else {
                self.expanded_playlist = None;
                self.expanded_playlist_items.clear();
            }
        }
    }

    pub(crate) fn toggle_saved_playlist_expanded(
        &mut self,
        playlist_id: i64,
        cx: &mut Context<Self>,
    ) {
        if self.expanded_playlist == Some(playlist_id) {
            self.expanded_playlist = None;
            self.expanded_playlist_items.clear();
        } else {
            self.expanded_playlist = Some(playlist_id);
            self.expanded_playlist_items = self.controller.saved_playlist_items(playlist_id);
        }
        cx.notify();
    }

    pub(crate) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_visible = !self.sidebar_visible;
        if self.sidebar_visible {
            match self.sidebar_tab {
                SidebarTab::History => self.reload_history(cx),
                SidebarTab::Saved => self.reload_saved_playlists(cx),
                SidebarTab::Library => self.reload_library(cx),
                SidebarTab::Favorites => self.reload_favorites(cx),
                SidebarTab::Playlist => {}
                // --- Subtitle Study Tools ---
                SidebarTab::Transcript => {
                    self.last_active_transcript_cue = None;
                }
            }
        }
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn set_sidebar_tab(&mut self, tab: SidebarTab, cx: &mut Context<Self>) {
        self.sidebar_tab = tab;
        match tab {
            SidebarTab::History => self.reload_history(cx),
            SidebarTab::Saved => self.reload_saved_playlists(cx),
            SidebarTab::Library => self.reload_library(cx),
            SidebarTab::Favorites => self.reload_favorites(cx),
            SidebarTab::Playlist => {}
            // --- Subtitle Study Tools ---
            SidebarTab::Transcript => {
                self.last_active_transcript_cue = None;
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Sliders
    // ------------------------------------------------------------------

    pub(crate) fn load_lyrics_dialog(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let Some(path) = lumina_platform::dialog::pick_lyrics_file().await else {
                return;
            };
            let lyrics = std::fs::read(&path).ok().and_then(|bytes| {
                let raw = decode_lyrics_bytes(&bytes);
                parse_lrc(&raw, LyricsSource::ManualFile).map(|mut lyrics| {
                    lyrics.source_path = Some(path.clone());
                    lyrics
                })
            });
            let _ = this.update(cx, |this, cx| {
                if let Some(lyrics) = lyrics {
                    this.audio_lyrics = Some(lyrics);
                    this.show_lyrics = true;
                    this.last_lyric_index = None;
                    this.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    this.osd
                        .show(this.locale.fmt(Key::LyricsLoaded, &[&name]), Instant::now());
                } else {
                    this.osd.show(
                        this.locale
                            .fmt(Key::NoLyricsIn, &[&path.display().to_string()]),
                        Instant::now(),
                    );
                }
                this.controls_visible = true;
                this.last_mouse_activity = Instant::now();
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------------
    // --- Audiophile Engine: live LRC offset + online lyrics ---
    // ------------------------------------------------------------------

    pub(crate) fn handle_lyrics_bar_action(
        &mut self,
        action: crate::lyrics_bar::LyricsBarAction,
        cx: &mut Context<Self>,
    ) {
        match action {
            crate::lyrics_bar::LyricsBarAction::Offset(delta) => {
                self.action_adjust_lyrics_offset(delta, cx);
            }
            crate::lyrics_bar::LyricsBarAction::ResetOffset => {
                self.action_reset_lyrics_offset(cx);
            }
            crate::lyrics_bar::LyricsBarAction::Save => {
                self.action_save_lyrics_offset(cx);
            }
            crate::lyrics_bar::LyricsBarAction::FetchOnline => {
                self.action_fetch_online_lyrics(cx);
            }
        }
    }

    pub(crate) fn action_adjust_lyrics_offset(&mut self, delta_secs: f64, cx: &mut Context<Self>) {
        let Some(lyrics) = self.audio_lyrics.as_mut() else {
            self.osd.show(
                i18n::translate(self.locale, Key::NoLyricsAvailable),
                Instant::now(),
            );
            self.controls_visible = true;
            self.last_mouse_activity = Instant::now();
            cx.notify();
            return;
        };
        lyrics.adjust_offset(delta_secs);
        let offset = lyrics.offset_secs;
        self.last_lyric_index = None;
        let message = self
            .locale
            .fmt(Key::LyricsOffsetChanged, &[&format!("{offset:+.1}s")]);
        self.osd.show(message, Instant::now());
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn action_reset_lyrics_offset(&mut self, cx: &mut Context<Self>) {
        let Some(lyrics) = self.audio_lyrics.as_mut() else {
            return;
        };
        lyrics.reset_offset();
        self.last_lyric_index = None;
        let message = self.locale.fmt(Key::LyricsOffsetChanged, &["0.0s"]);
        self.osd.show(message, Instant::now());
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn action_save_lyrics_offset(&mut self, cx: &mut Context<Self>) {
        let message = match self.audio_lyrics.as_ref() {
            None => i18n::translate(self.locale, Key::NoLyricsAvailable).to_string(),
            Some(lyrics) if lyrics.source_path.is_none() => {
                i18n::translate(self.locale, Key::LyricsNoFile).to_string()
            }
            Some(lyrics) => match lyrics.save_lrc_offset() {
                Ok(()) => i18n::translate(self.locale, Key::LyricsSaved).to_string(),
                Err(err) => self.locale.fmt(Key::LyricsSaveFailed, &[&err.to_string()]),
            },
        };
        self.osd.show(message, Instant::now());
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn action_fetch_online_lyrics(&mut self, cx: &mut Context<Self>) {
        if self.lyrics_fetching {
            return;
        }
        let snapshot = self.controller.snapshot().clone();
        let metadata = self.audio_metadata.clone();
        let audio_path = self.audio_path.clone();
        let title = metadata
            .as_ref()
            .and_then(|meta| meta.title.clone())
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                let title = snapshot.title.trim();
                (!title.is_empty()).then(|| title.to_string())
            })
            .or_else(|| {
                audio_path.as_ref().and_then(|path| {
                    path.file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                })
            })
            .unwrap_or_default();
        let artist = metadata
            .as_ref()
            .and_then(|meta| meta.artist.clone())
            .unwrap_or_default();
        let album = metadata.as_ref().and_then(|meta| meta.album.clone());
        let duration = if snapshot.duration > 0.0 {
            Some(snapshot.duration)
        } else {
            metadata
                .as_ref()
                .map(|meta| meta.duration_secs)
                .filter(|value| value.is_finite() && *value > 0.0)
        };
        if title.trim().is_empty() && artist.trim().is_empty() {
            self.osd.show(
                i18n::translate(self.locale, Key::NoLyricsAvailable),
                Instant::now(),
            );
            self.controls_visible = true;
            self.last_mouse_activity = Instant::now();
            cx.notify();
            return;
        }
        self.lyrics_fetching = true;
        self.osd.show(
            i18n::translate(self.locale, Key::LyricsFetchingStarted),
            Instant::now(),
        );
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
        let title_for_save = title.clone();
        let artist_for_save = artist.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let fetched = lumina_core::fetch_lrclib_lyrics(
                        &title,
                        &artist,
                        album.as_deref(),
                        duration,
                    )
                    .map_err(|err| err.to_string())?;
                    let saved = lumina_core::save_fetched_lyrics(
                        audio_path.as_deref(),
                        &title_for_save,
                        &artist_for_save,
                        &fetched.raw_lrc,
                    )
                    .map_err(|err| err.to_string())?;
                    let mut lyrics = parse_lrc(&fetched.raw_lrc, LyricsSource::SidecarFile)
                        .ok_or_else(|| "fetched lyrics could not be parsed".to_string())?;
                    lyrics.source_path = Some(saved.clone());
                    Ok::<_, String>((lyrics, saved))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.lyrics_fetching = false;
                match result {
                    Ok((lyrics, saved)) => {
                        this.audio_lyrics = Some(lyrics);
                        this.show_lyrics = true;
                        this.last_lyric_index = None;
                        this.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
                        let message = this
                            .locale
                            .fmt(Key::LyricsFetchedSaved, &[&saved.display().to_string()]);
                        this.osd.show(message, Instant::now());
                    }
                    Err(err) => {
                        let message = this.locale.fmt(Key::LyricsFetchFailed, &[&err.to_string()]);
                        this.osd.show(message, Instant::now());
                    }
                }
                this.controls_visible = true;
                this.last_mouse_activity = Instant::now();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn action_toggle_lyrics(&mut self, cx: &mut Context<Self>) {
        if self.audio_lyrics.is_none() {
            self.osd.show(
                i18n::translate(self.locale, Key::NoLyricsAvailable),
                Instant::now(),
            );
            self.controls_visible = true;
            self.last_mouse_activity = Instant::now();
            cx.notify();
            return;
        }
        self.show_lyrics = !self.show_lyrics;
        if self.show_lyrics {
            let active = self
                .audio_lyrics
                .as_ref()
                .and_then(|lyrics| lyrics.active_index(self.controller.snapshot().position));
            self.last_lyric_index = active;
            if let Some(index) = active {
                self.lyrics_scroll_handle.scroll_to_item(index);
            }
        }
        let key = if self.show_lyrics {
            Key::LyricsShown
        } else {
            Key::LyricsHidden
        };
        self.osd
            .show(i18n::translate(self.locale, key), Instant::now());
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Event pump
    // ------------------------------------------------------------------

    pub(crate) fn open_file_dialog(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(paths) = lumina_platform::dialog::pick_media_files().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some((first, rest)) = paths.split_first() {
                        let mut events = this
                            .controller
                            .open_source(MediaSource::LocalPath(first.clone()));
                        if !rest.is_empty() {
                            events.extend(
                                this.controller.enqueue_sources(
                                    rest.iter()
                                        .map(|path| MediaSource::LocalPath(path.clone()))
                                        .collect(),
                                ),
                            );
                        }
                        this.apply_and_show(events, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn open_folder_dialog(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(folder) = lumina_platform::dialog::pick_media_folder().await {
                let _ = this.update(cx, |this, cx| {
                    let events = this.controller.open_source(MediaSource::LocalPath(folder));
                    this.apply_and_show(events, cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn import_m3u_dialog(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(path) = lumina_platform::dialog::pick_playlist_file().await {
                let _ = this.update(cx, |this, cx| {
                    let events = this.controller.import_m3u_file(&path, false);
                    this.apply_and_show(events, cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn export_m3u_dialog(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(path) =
                lumina_platform::dialog::save_playlist_file("lumina-playlist.m3u").await
            {
                let _ = this.update(cx, |this, cx| {
                    let (message, is_error) = match this.controller.export_queue_to_m3u(&path) {
                        Ok(()) => (
                            i18n::translate(this.locale, Key::PlaylistExported).to_string(),
                            false,
                        ),
                        Err(err) => (
                            this.locale.fmt(Key::ExportFailed, &[&err.to_string()]),
                            true,
                        ),
                    };
                    if is_error {
                        tracing::warn!(%message, "playlist export failed");
                    }
                    this.osd.show(message, Instant::now());
                    this.controls_visible = true;
                    this.last_mouse_activity = Instant::now();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn load_subtitle_dialog(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Some(path) = lumina_platform::dialog::pick_subtitle_file().await {
                let _ = this.update(cx, |this, cx| {
                    let events = this.controller.add_external_subtitle(path);
                    this.apply_and_show(events, cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn is_software_renderer(&self) -> bool {
        self.controller
            .snapshot()
            .stats
            .renderer
            .to_ascii_lowercase()
            .contains("software")
    }

    pub(super) fn action_toggle_playback(&mut self, cx: &mut Context<Self>) {
        let events = self.controller.toggle_pause();
        self.apply_and_show(events, cx);
    }

    pub(super) fn action_seek_relative(&mut self, delta: f64, cx: &mut Context<Self>) {
        let events = self.controller.seek_relative(delta);
        self.apply_and_show(events, cx);
    }

    pub(crate) fn action_toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_mode {
            self.exit_mini_player(window, cx);
        }
        window.toggle_fullscreen();
        self.show_controls(cx);
    }

    pub(super) fn action_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        } else if window.is_fullscreen() {
            window.toggle_fullscreen();
            self.show_controls(cx);
        } else if self.open_menu.take().is_some() {
            cx.notify();
        } else if self.modal.is_some() {
            self.close_modal(window, cx);
        } else if self.mini_mode {
            self.exit_mini_player(window, cx);
        } else if self.sidebar_visible {
            self.sidebar_visible = false;
            cx.notify();
        } else if self.show_stats {
            self.show_stats = false;
            cx.notify();
        }
    }

    pub(crate) fn action_toggle_stats(&mut self, cx: &mut Context<Self>) {
        self.show_stats = !self.show_stats;
        if self.show_stats {
            self.controls_visible = true;
            self.last_mouse_activity = Instant::now();
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Stage rendering
    // ------------------------------------------------------------------
}
