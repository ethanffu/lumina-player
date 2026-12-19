use super::*;

/// What the window close control should do for the current preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseRequest {
    HideToTray,
    Exit,
}

pub(crate) fn close_request_action(close_to_tray: bool, tray_available: bool) -> CloseRequest {
    if close_to_tray && tray_available {
        CloseRequest::HideToTray
    } else {
        CloseRequest::Exit
    }
}

pub(super) fn audio_track_key(snapshot: &lumina_core::PlayerSnapshot) -> String {
    if snapshot.has_track_range() {
        format!(
            "cue:{:016x}",
            lumina_platform::snapshot_track_identity(snapshot)
        )
    } else {
        snapshot
            .source
            .as_ref()
            .map(MediaSource::storage_uri)
            .unwrap_or_else(|| snapshot.title.clone())
    }
}

pub(crate) fn lyrics_fetch_is_current(
    current_token: u64,
    expected_token: u64,
    current_key: &Option<String>,
    expected_key: &Option<String>,
) -> bool {
    current_token == expected_token && current_key == expected_key
}

pub(crate) fn embedded_transcript_request_is_current(
    current_token: u64,
    expected_token: u64,
    current_key: Option<&EmbeddedTranscriptKey>,
    expected_key: &EmbeddedTranscriptKey,
) -> bool {
    current_token == expected_token && current_key == Some(expected_key)
}

/// Validate the fetch token/active track *before* touching the filesystem so
/// late network results can never write lyrics after a track switch.
pub(crate) fn save_fetched_lyrics_if_current(
    audio_path: Option<&std::path::Path>,
    title: &str,
    artist: &str,
    raw_lrc: &str,
    current: (u64, &Option<String>),
    expected: (u64, &Option<String>),
) -> Option<Result<std::path::PathBuf, lumina_core::CoreError>> {
    if !lyrics_fetch_is_current(current.0, expected.0, current.1, expected.1) {
        return None;
    }
    Some(lumina_core::save_fetched_lyrics(
        audio_path, title, artist, raw_lrc,
    ))
}

/// Parse fetched online lyrics for display while preserving whether they are
/// synchronized LRC or an unsynchronized plain-lyrics fallback.
pub(crate) fn fetched_lyrics_for_display(
    fetched: &lumina_core::FetchedLyrics,
) -> Result<lumina_core::Lyrics, String> {
    let lyrics = fetched
        .to_lyrics()
        .ok_or_else(|| "fetched lyrics could not be parsed".to_string())?;
    if fetched.is_synced && !lyrics.synced {
        return Err("fetched lyrics did not contain synchronized timestamps".to_string());
    }
    Ok(lyrics)
}

/// Plain fallback lyrics may replace unsynced/missing lyrics, but never an
/// already displayed synced set.
pub(crate) fn apply_plain_lyrics_over_existing(existing: Option<&lumina_core::Lyrics>) -> bool {
    !existing.is_some_and(|lyrics| lyrics.synced)
}

/// Manual `.lrc` drops require an already loaded media source so lyrics are
/// never stored as orphans over the empty-player view.
pub(crate) fn manual_lyrics_load_blocked(snapshot: &lumina_core::PlayerSnapshot) -> bool {
    snapshot.source.is_none()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ManualLyricsLoadOutcome {
    NoMedia,
    Unparseable,
    Applied,
}

/// Apply a parsed manual `.lrc` load. A missing source leaves every piece of
/// lyrics/fetch state untouched; a successful replacement invalidates any
/// in-flight online fetch so stale callbacks cannot overwrite or cache lyrics.
pub(crate) fn apply_manual_lyrics_state(
    has_source: bool,
    parsed: Option<Lyrics>,
    audio_lyrics: &mut Option<Lyrics>,
    audio_lyrics_revision: &mut u64,
    lyrics_fetch_token: &mut u64,
    lyrics_fetching: &mut bool,
) -> ManualLyricsLoadOutcome {
    if !has_source {
        return ManualLyricsLoadOutcome::NoMedia;
    }
    let Some(lyrics) = parsed else {
        return ManualLyricsLoadOutcome::Unparseable;
    };
    *audio_lyrics = Some(lyrics);
    *audio_lyrics_revision = audio_lyrics_revision.wrapping_add(1);
    *lyrics_fetch_token = lyrics_fetch_token.wrapping_add(1);
    *lyrics_fetching = false;
    ManualLyricsLoadOutcome::Applied
}

/// Result of a lyrics offset adjust/reset action.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum LyricsOffsetOutcome {
    NoLyrics,
    Unsynced,
    Adjusted(f64),
}

/// Localized error key blocking offset adjustment for unsynced lyrics, or
/// `None` when the lyrics can be offset.
pub(crate) fn lyrics_offset_blocked_key(lyrics: Option<&lumina_core::Lyrics>) -> Option<Key> {
    match lyrics {
        Some(lyrics) if !lyrics.synced => Some(Key::LyricsUnsynced),
        _ => None,
    }
}

/// Offset adjust/reset actions (toolbar, keyboard and command palette) only
/// apply to synchronized lyrics; unsynced lyrics have no visible offset.
pub(crate) fn adjust_synced_lyrics_offset(
    lyrics: Option<&mut Lyrics>,
    delta_secs: f64,
) -> LyricsOffsetOutcome {
    match lyrics {
        None => LyricsOffsetOutcome::NoLyrics,
        Some(lyrics) => {
            if lyrics_offset_blocked_key(Some(lyrics)).is_some() {
                return LyricsOffsetOutcome::Unsynced;
            }
            lyrics.adjust_offset(delta_secs);
            LyricsOffsetOutcome::Adjusted(lyrics.offset_secs)
        }
    }
}

pub(crate) fn reset_synced_lyrics_offset(lyrics: Option<&mut Lyrics>) -> LyricsOffsetOutcome {
    match lyrics {
        None => LyricsOffsetOutcome::NoLyrics,
        Some(lyrics) => {
            if lyrics_offset_blocked_key(Some(lyrics)).is_some() {
                return LyricsOffsetOutcome::Unsynced;
            }
            lyrics.reset_offset();
            LyricsOffsetOutcome::Adjusted(lyrics.offset_secs)
        }
    }
}

/// Localized error key blocking the save-offset action (missing lyrics,
/// unsynced lyrics, or no backing `.lrc` file), or `None` when save may run.
pub(crate) fn lyrics_save_offset_blocked_key(lyrics: Option<&lumina_core::Lyrics>) -> Option<Key> {
    match lyrics {
        None => Some(Key::NoLyricsAvailable),
        Some(lyrics) if !lyrics.synced => Some(Key::LyricsUnsynced),
        Some(lyrics) if lyrics.source_path.is_none() => Some(Key::LyricsNoFile),
        Some(_) => None,
    }
}

/// Reconstruct plain text for explicitly saving unsynced lyrics. Synced
/// lyrics and empty line sets are rejected.
pub(crate) fn plain_lyrics_save_text(lyrics: &lumina_core::Lyrics) -> Option<String> {
    if lyrics.synced {
        return None;
    }
    let text = lyrics
        .lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    (!text.trim().is_empty()).then_some(text)
}

/// Cache key target for saved plain lyrics: CUE track ranges use a per-track
/// query key so the album backing file is never reused, while local files use
/// their canonical path and streams use title/artist.
pub(crate) fn plain_lyrics_save_target(
    snapshot: &lumina_core::PlayerSnapshot,
    metadata: Option<&AudioMetadata>,
    audio_path: Option<&std::path::Path>,
) -> (Option<PathBuf>, String, String) {
    let title = preferred_online_lyrics_title(
        snapshot,
        metadata.and_then(|meta| meta.title.as_deref()),
        audio_path,
    );
    let artist = metadata
        .and_then(|meta| meta.artist.clone())
        .unwrap_or_default();
    if snapshot.has_track_range() {
        (None, audio_track_key(snapshot), String::new())
    } else {
        (audio_path.map(Path::to_path_buf), title, artist)
    }
}

/// Query-keyed cache target `(title, artist)` for streams and ranged CUE
/// tracks, matching the key used when saving online or plain lyrics. Ordinary
/// local files use path-keyed caches and return `None`.
pub(crate) fn lyrics_query_cache_key(
    snapshot: &lumina_core::PlayerSnapshot,
    metadata: Option<&AudioMetadata>,
    audio_path: Option<&std::path::Path>,
) -> Option<(String, String)> {
    let (target, title, artist) = plain_lyrics_save_target(snapshot, metadata, audio_path);
    target.is_none().then_some((title, artist))
}

fn preferred_online_lyrics_title(
    snapshot: &lumina_core::PlayerSnapshot,
    metadata_title: Option<&str>,
    audio_path: Option<&std::path::Path>,
) -> String {
    let metadata_title = metadata_title.filter(|title| !title.trim().is_empty());
    let snapshot_title = snapshot.title.trim();
    let title = if snapshot.has_track_range() && !snapshot_title.is_empty() {
        Some(snapshot.title.clone())
    } else {
        metadata_title
            .map(str::to_string)
            .or_else(|| (!snapshot_title.is_empty()).then(|| snapshot.title.clone()))
    };
    title
        .or_else(|| {
            audio_path.and_then(|path| {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
        })
        .unwrap_or_default()
}

const STAGE_SINGLE_CLICK_DELAY: Duration = Duration::from_millis(400);

/// Whether a deferred single-click playback toggle should still run after the
/// double-click window elapsed. A second click or leaving Mini Player bumps
/// the token / clears `still_mini`, cancelling the pending toggle.
pub(crate) fn deferred_mini_click_applies(
    current_token: u64,
    scheduled_token: u64,
    still_mini: bool,
) -> bool {
    still_mini && current_token == scheduled_token
}

pub(crate) fn cancel_stage_click_token(token: &mut u64) {
    *token = token.wrapping_add(1);
}

/// Whether a deferred stage single-click playback toggle should still run.
/// Explicit playback changes, modal/menu overlays opened inside the delay
/// window, or a media/playback state change cancel the pending toggle.
pub(crate) fn deferred_stage_click_applies(
    current_token: u64,
    scheduled_token: u64,
    overlay_open: bool,
    state_changed: bool,
) -> bool {
    current_token == scheduled_token && !overlay_open && !state_changed
}

/// Overlay/layer dismissed by Escape (highest priority first). Popup menus
/// always close before leaving fullscreen, matching the command palette's
/// `exit_fullscreen` shortcut behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExitTarget {
    ContextMenu,
    OpenMenu,
    Fullscreen,
    Modal,
    MiniPlayer,
    Sidebar,
    Stats,
    None,
}

#[allow(clippy::too_many_arguments)]
fn exit_target(
    context_menu_open: bool,
    open_menu_open: bool,
    fullscreen: bool,
    modal_open: bool,
    mini_mode: bool,
    sidebar_visible: bool,
    show_stats: bool,
) -> ExitTarget {
    if context_menu_open {
        ExitTarget::ContextMenu
    } else if open_menu_open {
        ExitTarget::OpenMenu
    } else if fullscreen {
        ExitTarget::Fullscreen
    } else if modal_open {
        ExitTarget::Modal
    } else if mini_mode {
        ExitTarget::MiniPlayer
    } else if sidebar_visible {
        ExitTarget::Sidebar
    } else if show_stats {
        ExitTarget::Stats
    } else {
        ExitTarget::None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StageClickAction {
    ToggleFullscreen,
    ConsumeMenu,
    TogglePlayback,
}

pub(crate) fn stage_click_action(
    click_count: usize,
    context_menu_open: bool,
    open_menu_open: bool,
) -> StageClickAction {
    if click_count >= 2 {
        StageClickAction::ToggleFullscreen
    } else if context_menu_open || open_menu_open {
        StageClickAction::ConsumeMenu
    } else {
        StageClickAction::TogglePlayback
    }
}

/// Deterministic state transition for a fullscreen toggle action, shared by
/// the player shortcuts/title-bar path and the command palette. The caller
/// still drives the real GPUI window toggle after leaving Mini Player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FullscreenTogglePlan {
    pub exit_mini_player: bool,
    pub show_controls: bool,
}

pub(crate) fn plan_fullscreen_toggle(mini_mode: bool) -> FullscreenTogglePlan {
    FullscreenTogglePlan {
        exit_mini_player: mini_mode,
        show_controls: true,
    }
}

/// Window chrome visibility for the current render frame. Fullscreen hides the
/// client-side resize handles; HUD auto-hide hides the title bar and HUD while
/// leaving the stage (and sidebar) layout unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlayerChromeLayout {
    pub mini_player: bool,
    pub stage: bool,
    pub title_bar: bool,
    pub hud: bool,
    pub sidebar: bool,
    pub resize_handles: bool,
}

pub(crate) fn player_chrome_layout(
    controls_visible: bool,
    mini_mode: bool,
    sidebar_visible: bool,
    is_fullscreen: bool,
) -> PlayerChromeLayout {
    PlayerChromeLayout {
        mini_player: mini_mode,
        stage: !mini_mode,
        title_bar: controls_visible && !mini_mode,
        hud: controls_visible && !mini_mode,
        sidebar: sidebar_visible && !mini_mode,
        resize_handles: !is_fullscreen,
    }
}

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
        self.cancel_pending_stage_click();
        self.context_menu = None;
        let opening = self.open_menu != Some(kind);
        self.open_menu = if opening { Some(kind) } else { None };
        if opening && kind == MenuKind::Audio && self.supports_feature(BackendFeature::AudioDevices)
        {
            let _ = self.controller.refresh_audio_devices();
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn open_hud_menu(&mut self, kind: MenuKind, cx: &mut Context<Self>) {
        self.cancel_pending_stage_click();
        self.context_menu = None;
        self.open_menu = Some(kind);
        if kind == MenuKind::Audio && self.supports_feature(BackendFeature::AudioDevices) {
            let _ = self.controller.refresh_audio_devices();
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    /// Adjust volume by `delta`, clamping to the active backend's effective
    /// volume range (including `VolumeBoost` support) before issuing SetVolume.
    pub(crate) fn adjust_volume_guarded(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let snapshot = self.controller.snapshot();
        let target = capabilities::clamp_volume_for_capabilities(
            &snapshot.capabilities,
            snapshot.volume + delta,
        );
        self.controller.set_volume(target)
    }

    /// Adjust speed by `delta`, clamping to the active backend's speed range.
    pub(crate) fn adjust_speed_guarded(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let snapshot = self.controller.snapshot();
        let target = capabilities::clamp_speed_for_capabilities(
            &snapshot.capabilities,
            snapshot.speed + delta,
        );
        self.controller.set_speed(target)
    }

    pub(crate) fn on_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            return;
        }
        let (dx, dy) = crate::gestures::scroll_delta_px(event.delta);
        if !crate::gestures::is_vertical_scroll(dx, dy) {
            return;
        }
        if dy > 0.0 {
            let events = self.adjust_volume_guarded(lumina_core::backend::VOLUME_STEP);
            self.apply_and_show(events, cx);
        } else if dy < 0.0 {
            let events = self.adjust_volume_guarded(-lumina_core::backend::VOLUME_STEP);
            self.apply_and_show(events, cx);
        }
    }

    // ------------------------------------------------------------------
    // Stage gestures (Library Watch, Grid, Gestures & Tray)
    // ------------------------------------------------------------------

    fn stage_has_video(&self) -> bool {
        let snapshot = self.controller.snapshot();
        snapshot.has_video
            && snapshot
                .metadata
                .as_ref()
                .is_some_and(|metadata| metadata.has_video)
    }

    pub(super) fn on_stage_scroll(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some() {
            return;
        }
        let (dx, dy) = crate::gestures::scroll_delta_px(event.delta);
        if matches!(
            event.touch_phase,
            gpui::TouchPhase::Ended | gpui::TouchPhase::Cancelled
        ) {
            self.stage_gestures.swipe.reset();
        }
        let input = self.controller.config().input.clone();
        if event.modifiers.control && input.pinch_zoom && self.stage_has_video() {
            cx.stop_propagation();
            if !self.supports_feature(BackendFeature::VideoTransform) {
                return;
            }
            let delta = crate::gestures::scroll_zoom_delta(dy);
            if delta.abs() > 0.0001 {
                let events = self.controller.adjust_video_zoom(delta);
                self.apply_and_show(events, cx);
            }
            return;
        }
        if input.swipe_seek && crate::gestures::is_horizontal_scroll(dx, dy) {
            if let Some(seconds) = self.stage_gestures.swipe.update(dx, event.touch_phase) {
                let events = self.controller.seek_relative(seconds);
                self.apply_and_show(events, cx);
            }
            cx.stop_propagation();
        } else {
            self.on_scroll(event, cx);
        }
    }

    pub(super) fn on_stage_pinch(&mut self, event: &gpui::PinchEvent, cx: &mut Context<Self>) {
        if self.modal.is_some()
            || !self.controller.config().input.pinch_zoom
            || !self.stage_has_video()
            || !self.supports_feature(BackendFeature::VideoTransform)
        {
            return;
        }
        let delta = crate::gestures::pinch_zoom_delta(event.delta);
        if delta.abs() > 0.0001 {
            let events = self.controller.adjust_video_zoom(delta);
            self.apply_and_show(events, cx);
        }
    }

    pub(super) fn on_stage_right_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some() {
            return;
        }
        if !self.controller.config().input.right_drag_gestures {
            self.cancel_pending_stage_click();
            self.open_context_menu(event.position, window, cx);
            return;
        }
        let viewport = window.viewport_size();
        let sidebar = if self.sidebar_visible && !self.mini_mode {
            crate::sidebar::sidebar_width().as_f32()
        } else {
            0.0
        };
        let stage_width = (viewport.width.as_f32() - sidebar).max(1.0);
        self.stage_gestures.right_drag.begin(
            event.position.x.as_f32(),
            event.position.y.as_f32(),
            0.0,
            stage_width,
        );
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
    }

    pub(super) fn on_stage_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let right_pressed = event.pressed_button == Some(MouseButton::Right);
        if self
            .stage_gestures
            .right_drag
            .reset_if_button_released(right_pressed)
        {
            return;
        }
        if !self.stage_gestures.right_drag.is_pressed() {
            return;
        }
        if event.pressed_button != Some(MouseButton::Right) {
            self.stage_gestures.right_drag.cancel();
            cx.notify();
            return;
        }
        let update = self
            .stage_gestures
            .right_drag
            .update(event.position.x.as_f32(), event.position.y.as_f32());
        let crate::gestures::RightDragUpdate::Delta { mode, dx, dy } = update else {
            return;
        };
        let events = match mode {
            crate::gestures::RightDragMode::Seek => {
                if dx == 0.0 {
                    return;
                }
                self.controller
                    .seek_relative(crate::gestures::right_drag_seek_secs(dx))
            }
            crate::gestures::RightDragMode::Brightness => {
                if dy == 0.0
                    || !self.stage_has_video()
                    || !self.supports_feature(BackendFeature::VideoAdjustments)
                {
                    return;
                }
                self.controller
                    .adjust_video_brightness(crate::gestures::right_drag_brightness_delta(dy))
            }
            crate::gestures::RightDragMode::Volume => {
                if dy == 0.0 {
                    return;
                }
                let delta = crate::gestures::right_drag_volume_delta(dy);
                self.adjust_volume_guarded(delta)
            }
        };
        self.apply_and_show(events, cx);
    }

    pub(super) fn on_stage_right_up(
        &mut self,
        event: &gpui::MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.stage_gestures.right_drag.is_pressed() {
            return;
        }
        match self.stage_gestures.right_drag.end() {
            crate::gestures::RightDragEnd::Click => {
                self.cancel_pending_stage_click();
                self.open_context_menu(event.position, window, cx);
            }
            crate::gestures::RightDragEnd::Consumed => {
                self.controls_visible = true;
                self.last_mouse_activity = Instant::now();
                cx.notify();
            }
        }
    }

    pub(crate) fn request_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tray_available = self
            .platform
            .as_ref()
            .is_some_and(PlatformBridge::tray_watcher_active);
        match close_request_action(
            self.controller.config().appearance.close_to_tray,
            tray_available,
        ) {
            CloseRequest::HideToTray => self.hide_to_tray(window, cx),
            CloseRequest::Exit => {
                self.shutdown(Some(window));
                window.remove_window();
                cx.quit();
            }
        }
    }

    pub(crate) fn hide_to_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.window_hidden_in_tray {
            return;
        }
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if let Some(socket) = lumina_platform::niri::socket_for_window(window) {
            match lumina_platform::niri::ParkedWindow::hide(socket) {
                Ok(parked) => self.niri_parked_window = Some(parked),
                Err(err) => {
                    tracing::warn!(%err, "could not hide the player on Niri");
                    self.show_tray_window_error(Key::TrayHideFailed, cx);
                    return;
                }
            }
        }
        #[cfg(target_os = "windows")]
        if let Err(err) = crate::window_visibility::set_window_visible(window, false) {
            tracing::warn!(%err, "could not hide the player in the tray");
            self.show_tray_window_error(Key::TrayHideFailed, cx);
            return;
        }
        self.window_hidden_in_tray = true;
        self.controls_visible = false;
        self.title_bar_hovered = false;
        self.mini_player_hovered = false;
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if self.niri_parked_window.is_some() {
            cx.notify();
            return;
        }
        #[cfg(not(target_os = "windows"))]
        window.minimize_window();
        cx.notify();
    }

    #[cfg(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "windows"
    ))]
    fn show_tray_window_error(&mut self, key: Key, cx: &mut Context<Self>) {
        self.osd
            .show(i18n::translate(self.locale, key), Instant::now());
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn show_from_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if let Some(parked) = &self.niri_parked_window {
            if let Err(err) = parked.show() {
                tracing::warn!(%err, "could not restore the player on Niri");
                self.show_tray_window_error(Key::TrayRestoreFailed, cx);
                return;
            }
            self.niri_parked_window = None;
        }
        #[cfg(target_os = "windows")]
        if let Err(err) = crate::window_visibility::set_window_visible(window, true) {
            tracing::warn!(%err, "could not restore the player from the tray");
            self.show_tray_window_error(Key::TrayRestoreFailed, cx);
            return;
        }
        self.window_hidden_in_tray = false;
        #[cfg(not(target_os = "windows"))]
        window.activate_window();
        window.focus(&self.focus_handle, cx);
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn toggle_window_visibility(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.window_hidden_in_tray {
            self.show_from_tray(window, cx);
        } else {
            self.hide_to_tray(window, cx);
        }
    }

    /// Restore and foreground the main window for Raise/OpenPaths requests.
    ///
    /// A window hidden in the tray goes through [`Self::show_from_tray`]; a
    /// visible or minimized window is activated, restored by GPUI's platform
    /// `activate_window` and focused.
    pub(crate) fn restore_or_activate_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match crate::window_visibility::raise_action(self.window_hidden_in_tray) {
            crate::window_visibility::RaiseAction::ShowFromTray => {
                self.show_from_tray(window, cx);
            }
            crate::window_visibility::RaiseAction::ActivateAndFocus => {
                cx.activate(true);
                window.activate_window();
                window.focus(&self.focus_handle, cx);
                self.controls_visible = true;
                self.last_mouse_activity = Instant::now();
                cx.notify();
            }
        }
    }

    pub(super) fn cancel_pending_stage_click(&mut self) {
        cancel_stage_click_token(&mut self.stage_click_token);
    }

    pub(super) fn on_stage_click(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let action = stage_click_action(
            event.click_count(),
            self.context_menu.is_some(),
            self.open_menu.is_some(),
        );
        match action {
            StageClickAction::ToggleFullscreen => {
                self.cancel_pending_stage_click();
                self.action_toggle_fullscreen(window, cx);
                return;
            }
            StageClickAction::ConsumeMenu => {
                self.cancel_pending_stage_click();
                if self.context_menu.take().is_some() || self.open_menu.take().is_some() {
                    self.last_mouse_activity = Instant::now();
                    cx.notify();
                }
                return;
            }
            StageClickAction::TogglePlayback => {}
        }
        // Defer single-click play/pause until the platform double-click
        // interval has elapsed so a double click only toggles fullscreen.
        self.stage_click_token = self.stage_click_token.wrapping_add(1);
        let token = self.stage_click_token;
        let scheduled_status = self.controller.snapshot().status;
        let scheduled_source = self
            .controller
            .snapshot()
            .source
            .as_ref()
            .map(MediaSource::storage_uri);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(STAGE_SINGLE_CLICK_DELAY)
                .await;
            let _ = this.update(cx, |this, cx| {
                let overlay_open =
                    this.modal.is_some() || this.open_menu.is_some() || this.context_menu.is_some();
                let snapshot = this.controller.snapshot();
                let state_changed = snapshot.status != scheduled_status
                    || snapshot.source.as_ref().map(MediaSource::storage_uri) != scheduled_source;
                if !deferred_stage_click_applies(
                    this.stage_click_token,
                    token,
                    overlay_open,
                    state_changed,
                ) {
                    return;
                }
                let events = this.controller.toggle_pause();
                this.apply_and_show(events, cx);
            });
        })
        .detach();
    }

    /// Mini Player stage click handling. Video single-clicks are deferred so a
    /// double-click exits to the full player without ever toggling pause.
    pub(crate) fn on_mini_stage_click(
        &mut self,
        event: &ClickEvent,
        video_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        match crate::mini_player::mini_stage_click_action(event.click_count(), video_mode) {
            crate::mini_player::MiniStageClick::ReturnToFullPlayer => {
                self.cancel_pending_stage_click();
                self.exit_mini_player(window, cx);
            }
            crate::mini_player::MiniStageClick::TogglePlayback => {
                self.stage_click_token = self.stage_click_token.wrapping_add(1);
                let token = self.stage_click_token;
                let scheduled_status = self.controller.snapshot().status;
                let scheduled_source = self
                    .controller
                    .snapshot()
                    .source
                    .as_ref()
                    .map(MediaSource::storage_uri);
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(STAGE_SINGLE_CLICK_DELAY)
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if !deferred_mini_click_applies(
                            this.stage_click_token,
                            token,
                            this.mini_mode,
                        ) {
                            return;
                        }
                        let overlay_open = this.modal.is_some()
                            || this.open_menu.is_some()
                            || this.context_menu.is_some();
                        let snapshot = this.controller.snapshot();
                        let state_changed = snapshot.status != scheduled_status
                            || snapshot.source.as_ref().map(MediaSource::storage_uri)
                                != scheduled_source;
                        if !deferred_stage_click_applies(
                            this.stage_click_token,
                            token,
                            overlay_open,
                            state_changed,
                        ) {
                            return;
                        }
                        let events = this.controller.toggle_pause();
                        this.apply_and_show(events, cx);
                    });
                })
                .detach();
            }
            crate::mini_player::MiniStageClick::Ignore => {}
        }
    }

    // ------------------------------------------------------------------
    // Embedded subtitle transcript extraction lifecycle
    // ------------------------------------------------------------------

    /// Invalidate an in-flight embedded subtitle extraction and ask `ffmpeg`
    /// to terminate promptly via its cooperative cancellation flag.
    pub(crate) fn cancel_embedded_transcript(&mut self) {
        self.embedded_transcript_token = self.embedded_transcript_token.wrapping_add(1);
        if let Some(cancel) = self.embedded_transcript_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        self.embedded_transcript_status = EmbeddedTranscriptStatus::Idle;
    }

    /// Keep the Transcript extraction lifecycle synchronized with the active
    /// embedded track. Track changes cancel/discard stale work; when `auto` is
    /// true extraction starts only while the Transcript tab is visible.
    pub(crate) fn sync_embedded_transcript(&mut self, cx: &mut Context<Self>, auto: bool) -> bool {
        let mut dirty = false;
        let target = current_embedded_transcript_target(&self.controller);
        let target_key = target.as_ref().map(|target| target.key.clone());
        if self.embedded_transcript_key != target_key {
            self.cancel_embedded_transcript();
            self.embedded_transcript_key = target_key;
            self.embedded_transcript_ffmpeg_setting = None;
            self.embedded_transcript_ffmpeg_checked = false;
            dirty = true;
        }
        let Some(target) = target else {
            return dirty;
        };
        if !target.is_extractable() {
            if !matches!(
                self.embedded_transcript_status,
                EmbeddedTranscriptStatus::Idle
            ) || self.embedded_transcript_cancel.is_some()
            {
                self.cancel_embedded_transcript();
                dirty = true;
            }
            return dirty;
        }
        if self.controller.embedded_subtitle_document_loaded() {
            return dirty;
        }
        let configured = self.controller.config().export.ffmpeg_path.clone();
        match &self.embedded_transcript_status {
            EmbeddedTranscriptStatus::Extracting => return dirty,
            EmbeddedTranscriptStatus::Failed(_) if auto => return dirty,
            EmbeddedTranscriptStatus::Failed(_) => {
                self.embedded_transcript_status = EmbeddedTranscriptStatus::Idle;
                dirty = true;
            }
            EmbeddedTranscriptStatus::FfmpegMissing
                if auto
                    && self.embedded_transcript_ffmpeg_checked
                    && self.embedded_transcript_ffmpeg_setting == configured =>
            {
                return dirty;
            }
            EmbeddedTranscriptStatus::FfmpegMissing => {
                self.embedded_transcript_status = EmbeddedTranscriptStatus::Idle;
                dirty = true;
            }
            EmbeddedTranscriptStatus::Idle => {}
        }
        if auto
            && !(self.sidebar_visible && self.sidebar_tab == crate::sidebar::SidebarTab::Transcript)
        {
            return dirty;
        }
        let ffmpeg = if capabilities::external_ffmpeg_available() {
            lumina_core::detect_ffmpeg_binary(configured.as_deref())
        } else {
            None
        };
        self.embedded_transcript_ffmpeg_checked = true;
        self.embedded_transcript_ffmpeg_setting = configured;
        let Some(ffmpeg) = ffmpeg else {
            if self.embedded_transcript_status != EmbeddedTranscriptStatus::FfmpegMissing {
                self.embedded_transcript_status = EmbeddedTranscriptStatus::FfmpegMissing;
                dirty = true;
            }
            return dirty;
        };
        self.begin_embedded_transcript_extraction(target, ffmpeg, cx);
        true
    }

    /// Manual Transcript action / retry for embedded subtitle extraction.
    pub(crate) fn retry_embedded_transcript_extraction(&mut self, cx: &mut Context<Self>) {
        let dirty = self.sync_embedded_transcript(cx, false);
        if dirty {
            cx.notify();
        }
    }

    fn begin_embedded_transcript_extraction(
        &mut self,
        target: EmbeddedTranscriptTarget,
        ffmpeg: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.embedded_transcript_token = self.embedded_transcript_token.wrapping_add(1);
        let token = self.embedded_transcript_token;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if let Some(previous) = self.embedded_transcript_cancel.replace(cancel.clone()) {
            previous.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        self.embedded_transcript_status = EmbeddedTranscriptStatus::Extracting;
        let key = target.key;
        let media_path = target.media_path;
        let media_generation = key.media_generation;
        let stream_ordinal = target.stream_ordinal;
        let track_id = target.track_id;
        let cache_dir = lumina_core::extracted_subtitle_cache_dir();
        cx.spawn(async move |this, cx| {
            let task_cancel = cancel.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let cached = lumina_core::extract_embedded_subtitle_to_cache(
                        &ffmpeg,
                        &media_path,
                        stream_ordinal,
                        &cache_dir,
                        &task_cancel,
                    )?;
                    lumina_core::SubtitleDocument::from_path(&cached, Some("utf-8"))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let current_key =
                    current_embedded_transcript_target(&this.controller).map(|target| target.key);
                if !embedded_transcript_request_is_current(
                    this.embedded_transcript_token,
                    token,
                    current_key.as_ref(),
                    &key,
                ) {
                    return;
                }
                this.embedded_transcript_cancel = None;
                match result {
                    Ok(document) => {
                        let events = this.controller.set_embedded_subtitle_document(
                            track_id,
                            media_generation,
                            document,
                        );
                        this.embedded_transcript_status = EmbeddedTranscriptStatus::Idle;
                        if !events.is_empty() {
                            this.last_active_transcript_cue = None;
                            let _ = this.apply_controller_events(events, cx);
                        }
                    }
                    Err(err) => {
                        let message = err.to_string();
                        if message.contains("cancelled") {
                            this.embedded_transcript_status = EmbeddedTranscriptStatus::Idle;
                        } else {
                            this.embedded_transcript_status =
                                EmbeddedTranscriptStatus::Failed(message);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
        self.prune_pending_drop_lyrics();
        let mut state_changed = false;
        let mut forced = false;
        for event in events {
            match event {
                ControllerEvent::StateChanged => state_changed = true,
                ControllerEvent::PlaylistChanged => forced = true,
                ControllerEvent::HistoryChanged => {
                    self.history_dirty = true;
                    self.saved_playlists_dirty = true;
                    self.reload_continue_watching();
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::History {
                        self.reload_history(cx);
                        forced = true;
                    }
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::Saved {
                        self.reload_saved_playlists(cx);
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
                    self.saved_playlists_dirty = true;
                    self.sync_library_watcher();
                    // Newly scanned/backfilled rows may need metadata probes;
                    // restart bounded traversal and retry previously failed
                    // files while keeping completed probes deduplicated.
                    self.video_probe_queue.reset_for_library_change();
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::Library {
                        self.reload_library(cx);
                        forced = true;
                    }
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::Saved {
                        self.reload_saved_playlists(cx);
                        forced = true;
                    }
                }
                ControllerEvent::FavoritesChanged => {
                    self.sync_favorite_uris();
                    self.favorites_dirty = true;
                    if self.sidebar_visible && self.sidebar_tab == SidebarTab::Favorites {
                        self.reload_favorites(cx);
                        forced = true;
                    }
                }
                ControllerEvent::Osd(message) => {
                    let message = i18n::format_osd(self.locale, &message);
                    self.osd.show(message, Instant::now());
                    forced = true;
                }
                ControllerEvent::Notice(message) => {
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
                        let result = cx
                            .background_executor()
                            .spawn(async move { lumina_platform::power::suspend_blocking() })
                            .await;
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
                        let result = cx
                            .background_executor()
                            .spawn(async move { lumina_platform::power::lock_screen_blocking() })
                            .await;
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
        use lumina_platform::{AlwaysOnTopOutcome, set_always_on_top};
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
        let expanded: std::collections::HashSet<SmartPlaylistKind> = self
            .smart_playlists
            .iter()
            .filter(|state| state.expanded)
            .map(|state| state.kind)
            .collect();
        self.smart_playlists = SmartPlaylistKind::ALL
            .iter()
            .copied()
            .map(|kind| sidebar::SmartPlaylistState {
                kind,
                items: self.controller.smart_playlist_items(kind),
                expanded: expanded.contains(&kind),
            })
            .collect();
        let expanded_custom: std::collections::HashSet<i64> = self
            .custom_smart_playlists
            .iter()
            .filter(|state| state.expanded)
            .map(|state| state.playlist.id)
            .collect();
        self.custom_smart_playlists = self
            .controller
            .custom_smart_playlists()
            .into_iter()
            .map(|playlist| {
                let items = self.controller.custom_smart_playlist_items(playlist.id);
                let expanded = expanded_custom.contains(&playlist.id);
                sidebar::CustomSmartPlaylistState {
                    playlist,
                    items,
                    expanded,
                }
            })
            .collect();
    }

    pub(crate) fn toggle_smart_playlists_expanded(&mut self, cx: &mut Context<Self>) {
        self.smart_playlists_expanded = !self.smart_playlists_expanded;
        cx.notify();
    }

    pub(crate) fn toggle_smart_playlist_expanded(
        &mut self,
        kind: SmartPlaylistKind,
        cx: &mut Context<Self>,
    ) {
        if let Some(state) = self
            .smart_playlists
            .iter_mut()
            .find(|state| state.kind == kind)
        {
            state.expanded = !state.expanded;
        }
        cx.notify();
    }

    pub(crate) fn toggle_custom_smart_playlist_expanded(
        &mut self,
        id: i64,
        cx: &mut Context<Self>,
    ) {
        if let Some(state) = self
            .custom_smart_playlists
            .iter_mut()
            .find(|state| state.playlist.id == id)
        {
            state.expanded = !state.expanded;
        }
        cx.notify();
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

    pub(crate) fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_visible = self.sidebar_visible;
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
        } else if was_visible {
            self.clear_library_thumbnails(window);
        }
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn set_sidebar_tab(
        &mut self,
        tab: SidebarTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self.sidebar_tab;
        self.sidebar_tab = tab;
        if previous == SidebarTab::Library && tab != SidebarTab::Library {
            self.clear_library_thumbnails(window);
        }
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
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            let Some(path) = lumina_platform::dialog::pick_lyrics_file(&labels).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.load_lyrics_from_path(path, cx);
            });
        })
        .detach();
    }

    /// Parse and apply an external `.lrc` file to the current audio view.
    pub(crate) fn load_lyrics_from_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let has_source = !manual_lyrics_load_blocked(self.controller.snapshot());
        if has_source {
            self.pending_drop_lyrics = None;
        }
        let parsed = has_source
            .then(|| {
                std::fs::read(&path).ok().and_then(|bytes| {
                    let raw = decode_lyrics_bytes(&bytes);
                    parse_lrc(&raw, LyricsSource::ManualFile).map(|mut lyrics| {
                        lyrics.source_path = Some(path.clone());
                        lyrics
                    })
                })
            })
            .flatten();
        match apply_manual_lyrics_state(
            has_source,
            parsed,
            &mut self.audio_lyrics,
            &mut self.audio_lyrics_revision,
            &mut self.lyrics_fetch_token,
            &mut self.lyrics_fetching,
        ) {
            ManualLyricsLoadOutcome::Applied => {
                self.show_lyrics = true;
                self.last_lyric_index = None;
                self.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                self.osd
                    .show(self.locale.fmt(Key::LyricsLoaded, &[&name]), Instant::now());
            }
            ManualLyricsLoadOutcome::Unparseable => {
                self.osd.show(
                    self.locale
                        .fmt(Key::NoLyricsIn, &[&path.display().to_string()]),
                    Instant::now(),
                );
            }
            ManualLyricsLoadOutcome::NoMedia => {
                self.osd.show(
                    i18n::translate(self.locale, Key::OsdNoMediaLoaded),
                    Instant::now(),
                );
            }
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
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
            crate::lyrics_bar::LyricsBarAction::SavePlain => {
                self.action_save_plain_lyrics(cx);
            }
            crate::lyrics_bar::LyricsBarAction::ClearPlain => {
                self.action_clear_plain_lyrics(cx);
            }
            crate::lyrics_bar::LyricsBarAction::FetchOnline => {
                self.action_fetch_online_lyrics(cx);
            }
        }
    }

    pub(crate) fn action_adjust_lyrics_offset(&mut self, delta_secs: f64, cx: &mut Context<Self>) {
        match adjust_synced_lyrics_offset(self.audio_lyrics.as_mut(), delta_secs) {
            LyricsOffsetOutcome::NoLyrics => {
                self.osd.show(
                    i18n::translate(self.locale, Key::NoLyricsAvailable),
                    Instant::now(),
                );
            }
            LyricsOffsetOutcome::Unsynced => {
                self.osd.show(
                    i18n::translate(self.locale, Key::LyricsUnsynced),
                    Instant::now(),
                );
            }
            LyricsOffsetOutcome::Adjusted(offset) => {
                self.last_lyric_index = None;
                let message = self
                    .locale
                    .fmt(Key::LyricsOffsetChanged, &[&format!("{offset:+.1}s")]);
                self.osd.show(message, Instant::now());
            }
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn action_reset_lyrics_offset(&mut self, cx: &mut Context<Self>) {
        match reset_synced_lyrics_offset(self.audio_lyrics.as_mut()) {
            LyricsOffsetOutcome::NoLyrics => {}
            LyricsOffsetOutcome::Unsynced => {
                self.osd.show(
                    i18n::translate(self.locale, Key::LyricsUnsynced),
                    Instant::now(),
                );
                self.controls_visible = true;
                self.last_mouse_activity = Instant::now();
                cx.notify();
            }
            LyricsOffsetOutcome::Adjusted(_) => {
                self.last_lyric_index = None;
                let message = self.locale.fmt(Key::LyricsOffsetChanged, &["0.0s"]);
                self.osd.show(message, Instant::now());
                self.controls_visible = true;
                self.last_mouse_activity = Instant::now();
                cx.notify();
            }
        }
    }

    pub(crate) fn action_save_lyrics_offset(&mut self, cx: &mut Context<Self>) {
        let message = match lyrics_save_offset_blocked_key(self.audio_lyrics.as_ref()) {
            Some(key) => i18n::translate(self.locale, key).to_string(),
            None => match self.audio_lyrics.as_ref() {
                Some(lyrics) => match lyrics.save_lrc_offset() {
                    Ok(()) => i18n::translate(self.locale, Key::LyricsSaved).to_string(),
                    Err(err) => self.locale.fmt(Key::LyricsSaveFailed, &[&err.to_string()]),
                },
                None => i18n::translate(self.locale, Key::NoLyricsAvailable).to_string(),
            },
        };
        self.osd.show(message, Instant::now());
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn action_save_plain_lyrics(&mut self, cx: &mut Context<Self>) {
        let message = if self.audio_lyrics.is_none() {
            i18n::translate(self.locale, Key::NoLyricsAvailable).to_string()
        } else if self
            .audio_lyrics
            .as_ref()
            .is_some_and(|lyrics| lyrics.synced)
        {
            i18n::translate(self.locale, Key::LyricsPlainSaveSynced).to_string()
        } else if let Some(raw) = self.audio_lyrics.as_ref().and_then(plain_lyrics_save_text) {
            let snapshot = self.controller.snapshot().clone();
            let metadata = self.audio_metadata.clone();
            let (audio_path, title, artist) =
                plain_lyrics_save_target(&snapshot, metadata.as_ref(), self.audio_path.as_deref());
            match lumina_core::lyrics_online::save_plain_lyrics(
                audio_path.as_deref(),
                &title,
                &artist,
                &raw,
            ) {
                Ok(saved) => {
                    if let Some(lyrics) = self.audio_lyrics.as_mut() {
                        lyrics.source_path = Some(saved.clone());
                    }
                    self.locale
                        .fmt(Key::LyricsPlainSaved, &[&saved.display().to_string()])
                }
                Err(err) => self
                    .locale
                    .fmt(Key::LyricsPlainSaveFailed, &[&err.to_string()]),
            }
        } else {
            i18n::translate(self.locale, Key::NoLyricsAvailable).to_string()
        };
        self.osd.show(message, Instant::now());
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(crate) fn action_clear_plain_lyrics(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.controller.snapshot().clone();
        let metadata = self.audio_metadata.clone();
        let (audio_path, title, artist) =
            plain_lyrics_save_target(&snapshot, metadata.as_ref(), self.audio_path.as_deref());
        let message = match lumina_core::lyrics_online::clear_plain_lyrics(
            audio_path.as_deref(),
            &title,
            &artist,
        ) {
            Ok(true) => {
                if let Some(lyrics) = self.audio_lyrics.as_mut()
                    && !lyrics.synced
                    && lyrics
                        .source_path
                        .as_deref()
                        .is_some_and(lumina_core::lyrics_online::is_plain_lyrics_cache_path)
                {
                    lyrics.source_path = None;
                }
                i18n::translate(self.locale, Key::LyricsPlainCleared).to_string()
            }
            Ok(false) => i18n::translate(self.locale, Key::LyricsPlainNotCached).to_string(),
            Err(err) => self
                .locale
                .fmt(Key::LyricsPlainClearFailed, &[&err.to_string()]),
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
        let title = preferred_online_lyrics_title(
            &snapshot,
            metadata.as_ref().and_then(|meta| meta.title.as_deref()),
            audio_path.as_deref(),
        );
        let artist = metadata
            .as_ref()
            .and_then(|meta| meta.artist.clone())
            .unwrap_or_default();
        let album = metadata.as_ref().and_then(|meta| meta.album.clone());
        let track_duration = snapshot.display_duration();
        let duration = if track_duration.is_finite() && track_duration > 0.0 {
            Some(track_duration)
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
        self.lyrics_fetch_token = self.lyrics_fetch_token.wrapping_add(1);
        let fetch_token = self.lyrics_fetch_token;
        let expected_key = self.audio_loaded_key.clone();
        self.osd.show(
            i18n::translate(self.locale, Key::LyricsFetchingStarted),
            Instant::now(),
        );
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
        // A CUE track must never write a sidecar shared by the entire album.
        let (audio_path, title_for_save, artist_for_save) = if snapshot.has_track_range() {
            (None, audio_track_key(&snapshot), String::new())
        } else {
            (audio_path, title.clone(), artist.clone())
        };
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
                    let lyrics = fetched_lyrics_for_display(&fetched)?;
                    Ok::<_, String>((lyrics, fetched))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Validate the active track/token *before* writing anything to
                // disk so a fetch that outlives a track switch cannot save
                // stale lyrics beside the new or old file. Check both the
                // displayed audio key and the controller's live source so a
                // just-issued switch is rejected before the pump catches up.
                let current_key = Some(audio_track_key(this.controller.snapshot()));
                if !lyrics_fetch_is_current(
                    this.lyrics_fetch_token,
                    fetch_token,
                    &current_key,
                    &expected_key,
                ) {
                    return;
                }
                this.lyrics_fetching = false;
                match result {
                    Ok((mut lyrics, fetched)) => {
                        if fetched.is_synced {
                            match save_fetched_lyrics_if_current(
                                audio_path.as_deref(),
                                &title_for_save,
                                &artist_for_save,
                                &fetched.raw_lrc,
                                (this.lyrics_fetch_token, &current_key),
                                (fetch_token, &expected_key),
                            ) {
                                Some(Ok(saved)) => {
                                    lyrics.source_path = Some(saved.clone());
                                    this.audio_lyrics = Some(lyrics);
                                    this.audio_lyrics_revision =
                                        this.audio_lyrics_revision.wrapping_add(1);
                                    this.show_lyrics = true;
                                    this.last_lyric_index = None;
                                    this.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
                                    let message = this.locale.fmt(
                                        Key::LyricsFetchedSaved,
                                        &[&saved.display().to_string()],
                                    );
                                    this.osd.show(message, Instant::now());
                                }
                                Some(Err(err)) => {
                                    let message = this
                                        .locale
                                        .fmt(Key::LyricsFetchFailed, &[&err.to_string()]);
                                    this.osd.show(message, Instant::now());
                                }
                                None => return,
                            }
                        } else if apply_plain_lyrics_over_existing(this.audio_lyrics.as_ref()) {
                            // Plain fallback lyrics are displayed in memory only
                            // and never written beside or over a synced `.lrc`.
                            lyrics.source_path = None;
                            this.audio_lyrics = Some(lyrics);
                            this.audio_lyrics_revision = this.audio_lyrics_revision.wrapping_add(1);
                            this.show_lyrics = true;
                            this.last_lyric_index = None;
                            this.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
                            let message = i18n::translate(this.locale, Key::LyricsPlainLoaded);
                            this.osd.show(message, Instant::now());
                        } else {
                            let message = i18n::translate(this.locale, Key::LyricsPlainKeptSynced);
                            this.osd.show(message, Instant::now());
                        }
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
            let active = crate::audio_view::active_lyric_index(
                self.audio_lyrics.as_ref(),
                self.controller.snapshot(),
            );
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
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            if let Some(paths) = lumina_platform::dialog::pick_media_files(&labels).await {
                let _ = this.update(cx, |this, cx| {
                    if !paths.is_empty() {
                        let sources = paths
                            .into_iter()
                            .map(MediaSource::LocalPath)
                            .collect::<Vec<_>>();
                        let events = this.controller.open_sources(sources);
                        this.apply_and_show(events, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(crate) fn open_folder_dialog(&mut self, cx: &mut Context<Self>) {
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            if let Some(folder) = lumina_platform::dialog::pick_media_folder(&labels).await {
                let _ = this.update(cx, |this, cx| {
                    let events = this.controller.open_source(MediaSource::LocalPath(folder));
                    this.apply_and_show(events, cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn import_m3u_dialog(&mut self, cx: &mut Context<Self>) {
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            if let Some(path) = lumina_platform::dialog::pick_playlist_file(&labels).await {
                let _ = this.update(cx, |this, cx| {
                    let events = this.controller.import_m3u_file(&path, false);
                    this.apply_and_show(events, cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn export_m3u_dialog(&mut self, cx: &mut Context<Self>) {
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            if let Some(path) =
                lumina_platform::dialog::save_playlist_file("lumina-playlist.m3u", &labels).await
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

    pub(crate) fn export_bookmarks_dialog(
        &mut self,
        format: lumina_core::BookmarkExportFormat,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        let snapshot = self.controller.snapshot();
        if snapshot.bookmarks.is_empty() {
            self.osd.show(
                i18n::translate(self.locale, Key::NoBookmarksToExport),
                Instant::now(),
            );
            self.controls_visible = true;
            self.last_mouse_activity = Instant::now();
            cx.notify();
            return;
        }
        let title = snapshot.title.clone();
        let bookmarks = snapshot.bookmarks.clone();
        let default_name = lumina_core::bookmark_export_file_name(&title, format);
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            if let Some(path) =
                lumina_platform::dialog::save_bookmark_export_file(&default_name, format, &labels)
                    .await
            {
                let result = lumina_core::save_bookmark_export(&path, format, &title, &bookmarks);
                let _ = this.update(cx, |this, cx| {
                    let (message, is_error) = match result {
                        Ok(()) => {
                            let file_name = path
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.display().to_string());
                            (this.locale.fmt(Key::BookmarkExported, &[&file_name]), false)
                        }
                        Err(err) => (
                            this.locale.fmt(Key::ExportFailed, &[&err.to_string()]),
                            true,
                        ),
                    };
                    if is_error {
                        tracing::warn!(%message, "bookmark export failed");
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
        if !self.supports_feature(BackendFeature::ExternalSubtitles) {
            self.show_feature_unavailable(BackendFeature::ExternalSubtitles, cx);
            return;
        }
        let labels = i18n::dialog_labels(self.locale);
        cx.spawn(async move |this, cx| {
            if let Some(path) = lumina_platform::dialog::pick_subtitle_file(&labels).await {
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

    /// Show the localized degrade explanation for an unsupported feature in
    /// the OSD so keyboard/command entry points never fail silently.
    pub(crate) fn show_feature_unavailable(
        &mut self,
        feature: BackendFeature,
        cx: &mut Context<Self>,
    ) {
        self.osd.show(
            i18n::translate(self.locale, capabilities::degrade_key_for_feature(feature)),
            Instant::now(),
        );
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        cx.notify();
    }

    pub(super) fn action_toggle_playback(&mut self, cx: &mut Context<Self>) {
        self.cancel_pending_stage_click();
        let events = self.controller.toggle_pause();
        self.apply_and_show(events, cx);
    }

    pub(super) fn action_seek_relative(&mut self, delta: f64, cx: &mut Context<Self>) {
        let events = self.controller.seek_relative(delta);
        self.apply_and_show(events, cx);
    }

    pub(crate) fn action_toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let plan = plan_fullscreen_toggle(self.mini_mode);
        if plan.exit_mini_player {
            self.exit_mini_player(window, cx);
        }
        window.toggle_fullscreen();
        if plan.show_controls {
            self.show_controls(cx);
        }
    }

    pub(super) fn action_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match exit_target(
            self.context_menu.is_some(),
            self.open_menu.is_some(),
            window.is_fullscreen(),
            self.modal.is_some(),
            self.mini_mode,
            self.sidebar_visible,
            self.show_stats,
        ) {
            ExitTarget::ContextMenu => {
                self.context_menu = None;
                cx.notify();
            }
            ExitTarget::OpenMenu => {
                self.open_menu = None;
                cx.notify();
            }
            ExitTarget::Fullscreen => {
                window.toggle_fullscreen();
                self.show_controls(cx);
            }
            ExitTarget::Modal => self.close_modal(window, cx),
            ExitTarget::MiniPlayer => self.exit_mini_player(window, cx),
            ExitTarget::Sidebar => {
                self.sidebar_visible = false;
                self.clear_library_thumbnails(window);
                cx.notify();
            }
            ExitTarget::Stats => {
                self.show_stats = false;
                cx.notify();
            }
            ExitTarget::None => {}
        }
    }

    pub(crate) fn action_toggle_stats(&mut self, cx: &mut Context<Self>) {
        if !self.supports_feature(BackendFeature::Stats) {
            self.show_stats = false;
            self.show_feature_unavailable(BackendFeature::Stats, cx);
            return;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini_click_sequence_cancels_deferred_single_click_on_double_click() {
        let mut token = 0u64;
        // First click schedules a deferred pause toggle.
        token = token.wrapping_add(1);
        let scheduled = token;
        assert!(deferred_mini_click_applies(token, scheduled, true));
        // Second click of a double-click bumps the token and exits immediately,
        // so the scheduled single-click toggle no longer applies.
        token = token.wrapping_add(1);
        assert!(!deferred_mini_click_applies(token, scheduled, true));
        // Leaving Mini Player also cancels even without a token bump.
        assert!(!deferred_mini_click_applies(token, token, false));
    }

    #[test]
    fn close_request_policy_respects_close_to_tray() {
        assert_eq!(close_request_action(true, true), CloseRequest::HideToTray);
        assert_eq!(close_request_action(false, true), CloseRequest::Exit);
        assert_eq!(close_request_action(true, false), CloseRequest::Exit);
        assert_eq!(close_request_action(false, false), CloseRequest::Exit);
    }

    #[test]
    fn controller_osd_messages_are_localized_for_the_active_locale() {
        assert_eq!(
            i18n::format_osd(Locale::En, &OsdMessage::Volume(75.0)),
            "Volume 75%"
        );
        assert_eq!(
            i18n::format_osd(Locale::ZhCn, &OsdMessage::Volume(75.0)),
            "音量 75%"
        );
        assert_eq!(
            i18n::format_osd(
                Locale::ZhCn,
                &OsdMessage::SeekRelative {
                    delta_secs: 5,
                    target: "0:50".into(),
                },
            ),
            "跳转 +5 秒（0:50）"
        );
        assert_eq!(
            i18n::format_osd(Locale::En, &OsdMessage::ProfileApplied("Anime".into())),
            "Profile applied: Anime"
        );
        assert_eq!(
            i18n::format_osd(Locale::ZhCn, &OsdMessage::ProfileApplied("Anime".into())),
            "已应用配置：动漫"
        );
    }

    #[test]
    fn double_click_toggles_fullscreen_without_toggling_playback() {
        assert_eq!(
            stage_click_action(1, false, false),
            StageClickAction::TogglePlayback
        );
        assert_eq!(
            stage_click_action(2, false, false),
            StageClickAction::ToggleFullscreen
        );
        assert_eq!(
            stage_click_action(2, true, false),
            StageClickAction::ToggleFullscreen
        );
        assert_eq!(
            stage_click_action(1, true, false),
            StageClickAction::ConsumeMenu
        );
        assert_eq!(
            stage_click_action(1, false, true),
            StageClickAction::ConsumeMenu
        );
    }

    #[test]
    fn escape_closes_popup_menus_before_exiting_fullscreen() {
        assert_eq!(
            exit_target(false, true, true, false, false, false, false),
            ExitTarget::OpenMenu
        );
        assert_eq!(
            exit_target(true, true, true, false, false, false, false),
            ExitTarget::ContextMenu
        );
        assert_eq!(
            exit_target(false, false, true, false, false, false, false),
            ExitTarget::Fullscreen
        );
        assert_eq!(
            exit_target(false, false, false, false, false, true, true),
            ExitTarget::Sidebar
        );
        assert_eq!(
            exit_target(false, false, false, false, false, false, true),
            ExitTarget::Stats
        );
        assert_eq!(
            exit_target(false, false, false, false, false, false, false),
            ExitTarget::None
        );
    }

    #[test]
    fn fullscreen_toggle_plan_enters_exits_and_exits_mini_first() {
        let mut is_fullscreen = false;
        let mut mini_mode = false;

        // Enter fullscreen from windowed mode: toggles the window and reveals
        // the title bar/HUD chrome.
        let plan = plan_fullscreen_toggle(mini_mode);
        assert!(!plan.exit_mini_player);
        assert!(plan.show_controls);
        is_fullscreen = !is_fullscreen;
        let controls_visible = plan.show_controls;
        assert!(is_fullscreen);
        assert!(controls_visible);
        let chrome = player_chrome_layout(controls_visible, mini_mode, true, is_fullscreen);
        assert!(chrome.title_bar && chrome.hud && chrome.sidebar);
        assert!(!chrome.resize_handles, "fullscreen hides resize handles");

        // HUD auto-hide while fullscreen hides title bar/HUD but keeps the
        // stage and sidebar layout; resize handles stay hidden.
        let hidden = player_chrome_layout(false, mini_mode, true, is_fullscreen);
        assert!(!hidden.title_bar && !hidden.hud);
        assert!(hidden.stage && hidden.sidebar);
        assert!(!hidden.resize_handles);

        // Exit fullscreen from fullscreen mode restores handles and re-shows
        // controls.
        let plan = plan_fullscreen_toggle(mini_mode);
        assert!(!plan.exit_mini_player);
        is_fullscreen = !is_fullscreen;
        let controls_visible = plan.show_controls;
        assert!(!is_fullscreen);
        assert!(controls_visible);
        let chrome = player_chrome_layout(controls_visible, mini_mode, true, is_fullscreen);
        assert!(chrome.resize_handles);
        assert!(chrome.title_bar && chrome.hud);

        // Toggling from Mini Player exits Mini Player before toggling into
        // fullscreen so the saved windowed bounds remain intact.
        mini_mode = true;
        let plan = plan_fullscreen_toggle(mini_mode);
        assert!(plan.exit_mini_player);
        assert!(plan.show_controls);
        if plan.exit_mini_player {
            mini_mode = false;
        }
        is_fullscreen = !is_fullscreen;
        let controls_visible = plan.show_controls;
        assert!(!mini_mode);
        assert!(is_fullscreen);
        assert!(controls_visible);
        let mini_chrome = player_chrome_layout(true, true, true, false);
        assert!(mini_chrome.mini_player);
        assert!(!mini_chrome.stage && !mini_chrome.title_bar && !mini_chrome.hud);
        assert!(!mini_chrome.sidebar);
    }

    #[test]
    fn cue_lyrics_are_scoped_to_the_track_before_the_next_pump() {
        let mut snapshot = lumina_core::PlayerSnapshot {
            source: Some(MediaSource::LocalPath("album.flac".into())),
            title: "Same title".into(),
            ..Default::default()
        };
        assert_eq!(
            audio_track_key(&snapshot),
            snapshot.source.as_ref().unwrap().storage_uri()
        );
        snapshot.track_range_start = Some(0.0);
        snapshot.track_range_end = Some(60.0);
        let first = audio_track_key(&snapshot);
        snapshot.track_range_start = Some(60.0);
        snapshot.track_range_end = None;
        let second = audio_track_key(&snapshot);
        assert_ne!(
            lumina_core::lyrics_cache_path_for_query(&first, ""),
            lumina_core::lyrics_cache_path_for_query(&second, "")
        );
        assert!(!lyrics_fetch_is_current(1, 1, &Some(second), &Some(first)));
    }

    #[test]
    fn stale_lyrics_fetch_is_rejected_after_track_or_token_change() {
        let key_a = Some("file:///music/a.flac".to_string());
        let key_b = Some("file:///music/b.flac".to_string());
        assert!(lyrics_fetch_is_current(2, 2, &key_a, &key_a));
        assert!(!lyrics_fetch_is_current(3, 2, &key_a, &key_a));
        assert!(!lyrics_fetch_is_current(2, 2, &key_b, &key_a));
        assert!(!lyrics_fetch_is_current(2, 2, &None, &key_a));

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("lumina-lyrics-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("song.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let lrc = "[00:01.00]online line";
        assert!(
            save_fetched_lyrics_if_current(
                Some(&audio),
                "Song",
                "Artist",
                lrc,
                (3, &key_a),
                (2, &key_a),
            )
            .is_none()
        );
        assert!(
            save_fetched_lyrics_if_current(
                Some(&audio),
                "Song",
                "Artist",
                lrc,
                (2, &key_b),
                (2, &key_a),
            )
            .is_none()
        );
        assert!(!dir.join("song.lrc").exists());
        let saved = save_fetched_lyrics_if_current(
            Some(&audio),
            "Song",
            "Artist",
            lrc,
            (2, &key_a),
            (2, &key_a),
        )
        .unwrap()
        .unwrap();
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), lrc);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn online_lyrics_title_prefers_ranged_cue_track_title() {
        let ranged = lumina_core::PlayerSnapshot {
            title: "Track Two".into(),
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            ..lumina_core::PlayerSnapshot::default()
        };
        assert_eq!(
            preferred_online_lyrics_title(
                &ranged,
                Some("Backing Album"),
                Some(std::path::Path::new("/music/album.flac"))
            ),
            "Track Two"
        );
        let ordinary = lumina_core::PlayerSnapshot {
            title: "Snapshot Title".into(),
            ..lumina_core::PlayerSnapshot::default()
        };
        assert_eq!(
            preferred_online_lyrics_title(
                &ordinary,
                Some("Tagged Title"),
                Some(std::path::Path::new("/music/song.flac"))
            ),
            "Tagged Title"
        );
        assert_eq!(
            preferred_online_lyrics_title(
                &lumina_core::PlayerSnapshot::default(),
                None,
                Some(std::path::Path::new("/music/fallback.flac"))
            ),
            "fallback"
        );
    }

    #[test]
    fn embedded_transcript_request_identity_rejects_stale_tokens_and_tracks() {
        let key = EmbeddedTranscriptKey {
            media_path: PathBuf::from("/video/movie.mkv"),
            media_generation: 1,
            track_id: 10,
            stream_ordinal: 0,
        };
        let other_track = EmbeddedTranscriptKey {
            stream_ordinal: 1,
            ..key.clone()
        };
        let other_media_same_track = EmbeddedTranscriptKey {
            media_path: PathBuf::from("/video/other.mkv"),
            ..key.clone()
        };
        let reloaded_media_same_path = EmbeddedTranscriptKey {
            media_generation: 2,
            ..key.clone()
        };
        assert!(embedded_transcript_request_is_current(
            3,
            3,
            Some(&key),
            &key
        ));
        assert!(!embedded_transcript_request_is_current(
            4,
            3,
            Some(&key),
            &key
        ));
        assert!(!embedded_transcript_request_is_current(
            3,
            3,
            Some(&other_track),
            &key
        ));
        assert!(!embedded_transcript_request_is_current(3, 3, None, &key));
        assert!(!embedded_transcript_request_is_current(
            3,
            3,
            Some(&other_media_same_track),
            &key
        ));
        assert!(!embedded_transcript_request_is_current(
            3,
            3,
            Some(&reloaded_media_same_path),
            &key
        ));
    }

    #[test]
    fn embedded_transcript_view_states_cover_supported_track_outcomes() {
        let target = EmbeddedTranscriptTarget {
            key: EmbeddedTranscriptKey {
                media_path: PathBuf::from("/video/movie.mkv"),
                media_generation: 1,
                track_id: 10,
                stream_ordinal: 0,
            },
            media_path: PathBuf::from("/video/movie.mkv"),
            track_id: 10,
            stream_ordinal: 0,
            codec: Some("subrip".into()),
        };
        assert_eq!(
            embedded_transcript_view_state(&target, true, &EmbeddedTranscriptStatus::Idle),
            EmbeddedTranscriptViewState::ReadyToExtract
        );
        assert_eq!(
            embedded_transcript_view_state(&target, false, &EmbeddedTranscriptStatus::Extracting),
            EmbeddedTranscriptViewState::ReadyToExtract
        );
        assert_eq!(
            embedded_transcript_view_state(&target, true, &EmbeddedTranscriptStatus::Extracting),
            EmbeddedTranscriptViewState::Extracting
        );
        assert_eq!(
            embedded_transcript_view_state(&target, true, &EmbeddedTranscriptStatus::FfmpegMissing),
            EmbeddedTranscriptViewState::FfmpegMissing
        );
        assert_eq!(
            embedded_transcript_view_state(
                &target,
                true,
                &EmbeddedTranscriptStatus::Failed("exit status 1".into())
            ),
            EmbeddedTranscriptViewState::Failed("exit status 1".into())
        );
        let bitmap = EmbeddedTranscriptTarget {
            codec: Some("hdmv_pgs_subtitle".into()),
            ..target
        };
        assert_eq!(
            embedded_transcript_view_state(&bitmap, true, &EmbeddedTranscriptStatus::Extracting),
            EmbeddedTranscriptViewState::Unsupported
        );
    }

    #[test]
    fn offline_plain_fallback_does_not_replace_synced_lyrics() {
        const PLAIN_FIXTURE: &str = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../lumina-core/tests/fixtures/lrclib_plain_only.json"
        ));
        let track = lumina_core::parse_lrclib_track_response(PLAIN_FIXTURE)
            .expect("parsed plain fixture track");
        let fetched = lumina_core::FetchedLyrics {
            raw_lrc: track
                .best_plain_lyrics()
                .expect("plain lyrics fixture")
                .to_string(),
            track,
            from_search: false,
            is_synced: false,
        };
        let plain = fetched_lyrics_for_display(&fetched).expect("plain fallback display");
        assert!(!plain.synced);
        assert!(plain.source_path.is_none());
        assert_eq!(plain.lines.len(), 3);

        let synced = lumina_core::Lyrics {
            lines: vec![lumina_core::LyricLine {
                time_secs: 5.0,
                text: "local synced".into(),
                translation: None,
            }],
            offset_secs: 0.0,
            synced: true,
            source: lumina_core::LyricsSource::SidecarFile,
            source_path: Some(std::path::PathBuf::from("/music/song.lrc")),
        };
        assert!(!apply_plain_lyrics_over_existing(Some(&synced)));
        assert!(apply_plain_lyrics_over_existing(Some(&plain)));
        assert!(apply_plain_lyrics_over_existing(None));

        let mismatch = lumina_core::FetchedLyrics {
            track: fetched.track.clone(),
            raw_lrc: "plain text without timestamps".into(),
            from_search: false,
            is_synced: true,
        };
        assert!(fetched_lyrics_for_display(&mismatch).is_err());
    }

    #[test]
    fn lyrics_offset_actions_ignore_unsynced_and_update_synced_lyrics() {
        fn lyrics(synced: bool, offset_secs: f64) -> Lyrics {
            Lyrics {
                lines: vec![lumina_core::LyricLine {
                    time_secs: 1.0,
                    text: "line".into(),
                    translation: None,
                }],
                offset_secs,
                synced,
                source: lumina_core::LyricsSource::SidecarFile,
                source_path: None,
            }
        }

        // Keyboard (`Alt+[`/`Alt+]`) and command-palette offset shortcuts route
        // through `action_adjust_lyrics_offset`, which uses these guards.
        assert_eq!(
            adjust_synced_lyrics_offset(None, 0.5),
            LyricsOffsetOutcome::NoLyrics
        );
        assert_eq!(
            reset_synced_lyrics_offset(None),
            LyricsOffsetOutcome::NoLyrics
        );

        let mut unsynced = lyrics(false, 0.25);
        assert_eq!(
            adjust_synced_lyrics_offset(Some(&mut unsynced), 0.5),
            LyricsOffsetOutcome::Unsynced
        );
        assert_eq!(unsynced.offset_secs, 0.25);
        assert_eq!(
            reset_synced_lyrics_offset(Some(&mut unsynced)),
            LyricsOffsetOutcome::Unsynced
        );
        assert_eq!(unsynced.offset_secs, 0.25);

        let mut synced = lyrics(true, 0.0);
        assert_eq!(
            adjust_synced_lyrics_offset(Some(&mut synced), -0.5),
            LyricsOffsetOutcome::Adjusted(-0.5)
        );
        assert_eq!(synced.offset_secs, -0.5);
        assert_eq!(
            adjust_synced_lyrics_offset(Some(&mut synced), 1.0),
            LyricsOffsetOutcome::Adjusted(0.5)
        );
        assert_eq!(synced.offset_secs, 0.5);
        assert_eq!(
            reset_synced_lyrics_offset(Some(&mut synced)),
            LyricsOffsetOutcome::Adjusted(0.0)
        );
        assert_eq!(synced.offset_secs, 0.0);
    }

    #[test]
    fn unsynced_lyrics_offset_and_save_actions_are_blocked() {
        let unsynced = lumina_core::Lyrics {
            lines: vec![lumina_core::LyricLine {
                time_secs: 0.0,
                text: "plain".into(),
                translation: None,
            }],
            offset_secs: 0.0,
            synced: false,
            source: lumina_core::LyricsSource::ManualFile,
            source_path: Some(PathBuf::from(
                "/data/lumina-player/lyrics-cache/plain/song-1234.txt",
            )),
        };
        assert_eq!(
            lyrics_offset_blocked_key(Some(&unsynced)),
            Some(Key::LyricsUnsynced)
        );
        assert_eq!(
            lyrics_save_offset_blocked_key(Some(&unsynced)),
            Some(Key::LyricsUnsynced)
        );

        let mut synced = lumina_core::Lyrics {
            synced: true,
            source_path: None,
            ..unsynced.clone()
        };
        assert_eq!(lyrics_offset_blocked_key(Some(&synced)), None);
        assert_eq!(
            lyrics_save_offset_blocked_key(Some(&synced)),
            Some(Key::LyricsNoFile)
        );
        synced.source_path = Some(PathBuf::from("/music/song.lrc"));
        assert_eq!(lyrics_save_offset_blocked_key(Some(&synced)), None);
        assert_eq!(
            lyrics_save_offset_blocked_key(None),
            Some(Key::NoLyricsAvailable)
        );
        assert_eq!(lyrics_offset_blocked_key(None), None);

        // Core methods also refuse to mutate unsynced offsets.
        let mut unsynced = unsynced;
        unsynced.adjust_offset(0.5);
        assert_eq!(unsynced.offset_secs, 0.0);
        unsynced.reset_offset();
        assert_eq!(unsynced.offset_secs, 0.0);
        assert!(unsynced.save_lrc_offset().is_err());
    }

    #[test]
    fn manual_lyrics_load_invalidates_older_fetch_token() {
        let manual = Lyrics {
            lines: vec![lumina_core::LyricLine {
                time_secs: 2.0,
                text: "manual line".into(),
                translation: None,
            }],
            offset_secs: 0.0,
            synced: true,
            source: LyricsSource::ManualFile,
            source_path: Some(PathBuf::from("/music/song.lrc")),
        };
        let mut audio_lyrics = Some(Lyrics {
            lines: vec![lumina_core::LyricLine {
                time_secs: 1.0,
                text: "online line".into(),
                translation: None,
            }],
            offset_secs: 0.0,
            synced: true,
            source: LyricsSource::SidecarFile,
            source_path: None,
        });
        let mut revision = 3;
        let mut fetch_token = 9;
        let mut fetching = true;
        let outcome = apply_manual_lyrics_state(
            true,
            Some(manual.clone()),
            &mut audio_lyrics,
            &mut revision,
            &mut fetch_token,
            &mut fetching,
        );
        assert_eq!(outcome, ManualLyricsLoadOutcome::Applied);
        assert_eq!(audio_lyrics, Some(manual));
        assert_eq!(revision, 4);
        assert_eq!(fetch_token, 10);
        assert!(!fetching);
        let key = Some("file:///music/song.flac".to_string());
        assert!(!lyrics_fetch_is_current(fetch_token, 9, &key, &key));
    }

    #[test]
    fn no_source_lyrics_drop_is_blocked_without_mutating_state() {
        let empty = lumina_core::PlayerSnapshot::default();
        assert!(manual_lyrics_load_blocked(&empty));
        let loaded = lumina_core::PlayerSnapshot {
            source: Some(MediaSource::LocalPath(PathBuf::from("/music/song.flac"))),
            ..lumina_core::PlayerSnapshot::default()
        };
        assert!(!manual_lyrics_load_blocked(&loaded));

        let mut audio_lyrics = None;
        let mut revision = 2;
        let mut fetch_token = 5;
        let mut fetching = true;
        let parsed = Lyrics {
            lines: vec![lumina_core::LyricLine {
                time_secs: 1.0,
                text: "orphan".into(),
                translation: None,
            }],
            offset_secs: 0.0,
            synced: true,
            source: LyricsSource::ManualFile,
            source_path: Some(PathBuf::from("/music/orphan.lrc")),
        };
        let outcome = apply_manual_lyrics_state(
            false,
            Some(parsed),
            &mut audio_lyrics,
            &mut revision,
            &mut fetch_token,
            &mut fetching,
        );
        assert_eq!(outcome, ManualLyricsLoadOutcome::NoMedia);
        assert!(audio_lyrics.is_none());
        assert_eq!(revision, 2);
        assert_eq!(fetch_token, 5);
        assert!(fetching);
    }

    #[test]
    fn explicit_playback_and_overlays_cancel_deferred_stage_click() {
        let mut token = 0u64;
        token = token.wrapping_add(1);
        let scheduled = token;
        assert!(deferred_stage_click_applies(token, scheduled, false, false));
        cancel_stage_click_token(&mut token);
        assert!(!deferred_stage_click_applies(
            token, scheduled, false, false
        ));
        assert!(!deferred_stage_click_applies(
            scheduled, scheduled, true, false
        ));
        assert!(!deferred_stage_click_applies(
            scheduled, scheduled, false, true
        ));
        assert!(deferred_stage_click_applies(
            scheduled, scheduled, false, false
        ));
    }

    #[test]
    fn plain_lyrics_save_text_and_target_scope_cue_tracks() {
        let plain = lumina_core::Lyrics {
            lines: vec![
                lumina_core::LyricLine {
                    time_secs: 0.0,
                    text: "Line one".into(),
                    translation: None,
                },
                lumina_core::LyricLine {
                    time_secs: 0.0,
                    text: "Line two".into(),
                    translation: None,
                },
            ],
            offset_secs: 0.0,
            synced: false,
            source: lumina_core::LyricsSource::SidecarFile,
            source_path: None,
        };
        assert_eq!(
            plain_lyrics_save_text(&plain).as_deref(),
            Some("Line one\nLine two")
        );
        let synced = lumina_core::Lyrics {
            synced: true,
            ..plain.clone()
        };
        assert!(plain_lyrics_save_text(&synced).is_none());
        let empty = lumina_core::Lyrics {
            lines: Vec::new(),
            ..plain.clone()
        };
        assert!(plain_lyrics_save_text(&empty).is_none());

        let ranged = lumina_core::PlayerSnapshot {
            title: "Track Two".into(),
            source: Some(MediaSource::LocalPath("album.flac".into())),
            track_range_start: Some(60.0),
            track_range_end: Some(120.0),
            ..lumina_core::PlayerSnapshot::default()
        };
        let metadata = AudioMetadata {
            title: Some("Tagged Album".into()),
            artist: Some("Artist".into()),
            ..AudioMetadata::default()
        };
        let (target, title, artist) = plain_lyrics_save_target(
            &ranged,
            Some(&metadata),
            Some(std::path::Path::new("/music/album.flac")),
        );
        assert!(target.is_none());
        assert_eq!(title, audio_track_key(&ranged));
        assert!(artist.is_empty());

        let ordinary = lumina_core::PlayerSnapshot {
            title: "Snapshot Title".into(),
            ..lumina_core::PlayerSnapshot::default()
        };
        let (target, title, artist) = plain_lyrics_save_target(
            &ordinary,
            Some(&metadata),
            Some(std::path::Path::new("/music/song.flac")),
        );
        assert_eq!(target, Some(PathBuf::from("/music/song.flac")));
        assert_eq!(title, "Tagged Album");
        assert_eq!(artist, "Artist");
    }
}
