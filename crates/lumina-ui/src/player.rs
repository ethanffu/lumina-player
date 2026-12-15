//! Main player view: composes the video canvas / audio view, HUD, OSD,
//! diagnostics overlay, sidebar, menus, keybindings and the backend event pump.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use gpui::prelude::*;
use gpui::{
    AnyElement, AppContext, Bounds, ClickEvent, Context, FocusHandle, FontWeight, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Render, RenderImage, ScrollDelta,
    ScrollEvent, ScrollHandle, Size, StatefulInteractiveElement, Styled, Subscription, Window,
    WindowAppearance, div, hsla, linear_color_stop, linear_gradient, point, px, rgba,
};
use gpui_component::ActiveTheme as _;
use gpui_component::input::InputState;
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit_assets::IconName;
use lumina_backend_mpv::{
    FrameExchange, ThumbnailFrame, ThumbnailService, VideoFrame, thumbnail_bucket_secs,
};
use lumina_core::{
    AppThemeMode, AudioMetadata, ControllerEvent, FavoriteEntry, HistoryEntry, LibraryFolder,
    LibraryItem, Lyrics, LyricsSource, MediaKind, MediaSource, PlaybackController, PlaybackEvent,
    PlaybackStatus, PlaylistItem, PlaylistRecord, RepeatMode, ScreenshotMode, VIDEO_ZOOM_STEP,
    cache_audio_artwork, decode_lyrics_bytes, extract_audio_metadata, find_media_in_dir,
    is_playlist_path, is_subtitle_path, load_lyrics_for_audio, parse_lrc, scan_library_folder,
};
use lumina_platform::{
    LoopStatus as PlatformLoopStatus, PlatformBridge, PlatformCommand, source_from_arg,
};
use smallvec::SmallVec;

use crate::audio_view::{self, AudioViewProps, decode_artwork};
use crate::context_menu::{self, ContextMenuState};
use crate::controls;
use crate::i18n::{self, Key, Locale};
use crate::keymap::*;
use crate::mini_player;
use crate::modals::{self, Modal};
use crate::osd::{OsdState, render_osd};
use crate::sidebar::{self, SidebarTab};
use crate::stats_overlay;
use crate::theme;
use crate::video_canvas;

/// Popup menu currently open above the HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    Speed,
    Audio,
    Video,
    Subtitles,
    Chapters,
    HwDec,
    Bookmarks,
    SleepTimer,
}

/// Hover state for the seek-bar preview card.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SeekHover {
    pub fraction: f32,
    pub position_secs: f64,
}

const VIEWPORT_DEBOUNCE: Duration = Duration::from_millis(120);
const FRAME_POLL_ACTIVE: Duration = Duration::from_millis(8);
const FRAME_POLL_IDLE: Duration = Duration::from_millis(30);

/// Root GPUI view of the player window.
pub struct PlayerView {
    pub(crate) controller: PlaybackController,
    frames: FrameExchange,
    event_rx: Receiver<PlaybackEvent>,
    last_frame_generation: u64,
    current_frame: Option<Arc<RenderImage>>,

    pub(crate) focus_handle: FocusHandle,
    pub(crate) modal_focus_handle: FocusHandle,
    pub(crate) controls_visible: bool,
    pub(crate) last_mouse_activity: Instant,
    pub(crate) hud_hovered: bool,
    pub(crate) open_menu: Option<MenuKind>,

    pub(crate) seek_slider: gpui::Entity<SliderState>,
    pub(crate) volume_slider: gpui::Entity<SliderState>,
    seek_dragging: bool,
    seek_preview: Option<f64>,
    volume_dragging: bool,
    _slider_subscriptions: Vec<Subscription>,

    pub(crate) seek_hover: Option<SeekHover>,
    pub(crate) seek_bar_bounds: Rc<Cell<Bounds<gpui::Pixels>>>,
    pub(crate) hover_thumbnail: Option<Arc<RenderImage>>,
    hover_thumbnail_key: Option<(String, u64)>,
    hover_thumbnail_request_key: Option<(String, u64)>,
    thumbnail_service: ThumbnailService,
    pub(crate) context_menu: Option<ContextMenuState>,

    pub(crate) osd: OsdState,
    pub(crate) sidebar_visible: bool,
    pub(crate) sidebar_tab: SidebarTab,
    pub(crate) history: Vec<HistoryEntry>,
    history_dirty: bool,
    pub(crate) history_filter: gpui::Entity<InputState>,
    _history_filter_subscription: Subscription,
    pub(crate) saved_playlists: Vec<PlaylistRecord>,
    saved_playlists_dirty: bool,
    pub(crate) expanded_playlist: Option<i64>,
    pub(crate) expanded_playlist_items: Vec<PlaylistItem>,
    pub(crate) queue_filter: gpui::Entity<InputState>,
    _queue_filter_subscription: Subscription,
    pub(crate) library_folders: Vec<LibraryFolder>,
    pub(crate) library_items: Vec<LibraryItem>,
    pub(crate) library_kind_filter: Option<MediaKind>,
    pub(crate) library_filter: gpui::Entity<InputState>,
    _library_filter_subscription: Subscription,
    library_dirty: bool,
    pub(crate) library_scanning: bool,
    pub(crate) favorites: Vec<FavoriteEntry>,
    pub(crate) favorites_filter: gpui::Entity<InputState>,
    _favorites_filter_subscription: Subscription,
    favorites_dirty: bool,
    pub(crate) modal: Option<Modal>,
    pub(crate) show_stats: bool,
    pub(crate) always_on_top: bool,
    pub(crate) mini_mode: bool,
    pre_mini_size: Option<Size<gpui::Pixels>>,
    pre_mini_sidebar: bool,
    pre_mini_always_on_top: bool,
    pub(crate) mini_seek_bounds: Rc<Cell<Bounds<gpui::Pixels>>>,
    pub(crate) locale: Locale,
    platform: Option<PlatformBridge>,
    platform_rx: Option<Receiver<PlatformCommand>>,

    pub(crate) audio_metadata: Option<AudioMetadata>,
    pub(crate) audio_artwork: Option<Arc<RenderImage>>,
    pub(crate) art_url: Option<String>,
    audio_loaded_key: Option<String>,
    audio_path: Option<PathBuf>,
    pub(crate) audio_lyrics: Option<Lyrics>,
    pub(crate) show_lyrics: bool,
    pub(crate) last_lyric_index: Option<usize>,
    lyrics_scroll_handle: ScrollHandle,

    last_appearance: WindowAppearance,
    last_window_title: String,
    pending_viewport: Option<(u32, u32)>,
    last_viewport_sent: Option<(u32, u32)>,
    viewport_token: u64,
    last_sleep_tick: Instant,
    shut_down: bool,
}

impl PlayerView {
    /// Create the player view. The caller wires the controller, the frame
    /// exchange and the backend event receiver produced by `MpvBackend`.
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        controller: PlaybackController,
        frames: FrameExchange,
        event_rx: Receiver<PlaybackEvent>,
        platform: Option<PlatformBridge>,
    ) -> Self {
        let initial_locale = Locale::from_language(controller.config().appearance.language);
        let initial_theme_mode = controller.config().appearance.theme_mode;
        theme::apply_theme_mode(initial_theme_mode, window, cx);
        let platform_rx = platform.as_ref().map(PlatformBridge::commands);

        let focus_handle = cx.focus_handle();
        let modal_focus_handle = cx.focus_handle();
        let seek_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(1000.0)
                .step(1.0)
                .default_value(0.0)
        });
        let initial_volume = controller.snapshot().volume as f32;
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(150.0)
                .step(1.0)
                .default_value(initial_volume)
        });

        let seek_sub = cx.subscribe(&seek_slider, |this, _state, event: &SliderEvent, cx| {
            this.on_seek_slider_event(event, cx)
        });
        let volume_sub = cx.subscribe(&volume_slider, |this, _state, event: &SliderEvent, cx| {
            this.on_volume_slider_event(event, cx)
        });
        let queue_filter = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(initial_locale, Key::FilterQueuePlaceholder))
        });
        let queue_filter_sub = cx.subscribe(
            &queue_filter,
            |_this, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify();
            },
        );
        let history_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::translate(
                initial_locale,
                Key::SearchHistoryPlaceholder,
            ))
        });
        let history_filter_sub = cx.subscribe(
            &history_filter,
            |_this, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify();
            },
        );
        let library_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::translate(
                initial_locale,
                Key::SearchLibraryPlaceholder,
            ))
        });
        let library_filter_sub = cx.subscribe(
            &library_filter,
            |_this, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify();
            },
        );
        let favorites_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::translate(
                initial_locale,
                Key::SearchFavoritesPlaceholder,
            ))
        });
        let favorites_filter_sub = cx.subscribe(
            &favorites_filter,
            |_this, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify();
            },
        );

        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = weak.update(cx, |this, _cx| this.shutdown(Some(window)));
            true
        });

        let view = Self {
            controller,
            frames,
            event_rx,
            last_frame_generation: 0,
            current_frame: None,
            focus_handle: focus_handle.clone(),
            modal_focus_handle,
            controls_visible: true,
            last_mouse_activity: Instant::now(),
            hud_hovered: false,
            open_menu: None,
            seek_slider,
            volume_slider,
            seek_dragging: false,
            seek_preview: None,
            volume_dragging: false,
            _slider_subscriptions: vec![seek_sub, volume_sub],
            seek_hover: None,
            seek_bar_bounds: Rc::new(Cell::new(Bounds {
                origin: point(px(0.), px(0.)),
                size: gpui::size(px(0.), px(0.)),
            })),
            hover_thumbnail: None,
            hover_thumbnail_key: None,
            hover_thumbnail_request_key: None,
            thumbnail_service: ThumbnailService::new(),
            context_menu: None,
            osd: OsdState::new(),
            sidebar_visible: false,
            sidebar_tab: SidebarTab::Playlist,
            history: Vec::new(),
            history_dirty: true,
            history_filter,
            _history_filter_subscription: history_filter_sub,
            saved_playlists: Vec::new(),
            saved_playlists_dirty: true,
            expanded_playlist: None,
            expanded_playlist_items: Vec::new(),
            queue_filter,
            _queue_filter_subscription: queue_filter_sub,
            library_folders: Vec::new(),
            library_items: Vec::new(),
            library_kind_filter: None,
            library_filter,
            _library_filter_subscription: library_filter_sub,
            library_dirty: true,
            library_scanning: false,
            favorites: Vec::new(),
            favorites_filter,
            _favorites_filter_subscription: favorites_filter_sub,
            favorites_dirty: true,
            modal: None,
            show_stats: false,
            always_on_top: false,
            mini_mode: false,
            pre_mini_size: None,
            pre_mini_sidebar: false,
            pre_mini_always_on_top: false,
            mini_seek_bounds: Rc::new(Cell::new(Bounds {
                origin: point(px(0.), px(0.)),
                size: gpui::size(px(0.), px(0.)),
            })),
            locale: initial_locale,
            platform,
            platform_rx,
            audio_metadata: None,
            audio_artwork: None,
            art_url: None,
            audio_loaded_key: None,
            audio_path: None,
            audio_lyrics: None,
            show_lyrics: true,
            last_lyric_index: None,
            lyrics_scroll_handle: ScrollHandle::new(),
            last_appearance: window.appearance(),
            last_window_title: String::new(),
            pending_viewport: None,
            last_viewport_sent: None,
            viewport_token: 0,
            last_sleep_tick: Instant::now(),
            shut_down: false,
        };

        focus_handle.focus(window, cx);

        // Foreground pump: drains backend events and checks for new frames.
        // It only calls cx.notify() when something actually changed, so a
        // paused or idle player performs no uploads and no redraws.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let active = this.update_in(cx, |this, window, cx| {
                    this.pump(window, cx);
                    this.video_active()
                });
                let delay = match active {
                    Ok(true) => FRAME_POLL_ACTIVE,
                    Ok(false) => FRAME_POLL_IDLE,
                    Err(_) => break,
                };
                cx.background_executor().timer(delay).await;
            }
        })
        .detach();

        view
    }

    pub(crate) fn snapshot(&self) -> lumina_core::PlayerSnapshot {
        self.controller.snapshot().clone()
    }

    pub(crate) fn current_frame(&self) -> Option<Arc<RenderImage>> {
        self.current_frame.clone()
    }

    fn video_active(&self) -> bool {
        let snapshot = self.controller.snapshot();
        snapshot.status == PlaybackStatus::Playing && snapshot.has_video
    }

    /// Refresh every input placeholder after a language change.
    pub(crate) fn refresh_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let locale = self.locale;
        let filters = [
            (&self.queue_filter, Key::FilterQueuePlaceholder),
            (&self.history_filter, Key::SearchHistoryPlaceholder),
            (&self.library_filter, Key::SearchLibraryPlaceholder),
            (&self.favorites_filter, Key::SearchFavoritesPlaceholder),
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
                Modal::BookmarkLabel(modal) => {
                    let placeholder = i18n::translate(locale, Key::BookmarkLabelPlaceholder);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
                Modal::Settings(modal) => {
                    let updates = [
                        (&modal.subtitle_font, "Noto Sans CJK SC"),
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
                            &modal.headers_input,
                            i18n::translate(locale, Key::SettingsHeadersPlaceholder),
                        ),
                    ];
                    for (input, placeholder) in updates {
                        let placeholder = placeholder.to_string();
                        input.update(cx, |state, cx| {
                            state.set_placeholder(placeholder, window, cx);
                        });
                    }
                }
                Modal::GlobalSearch(modal) => {
                    let placeholder = i18n::translate(locale, Key::GlobalSearchPlaceholder);
                    modal.input.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx);
                    });
                }
            }
        }
    }

    pub(crate) fn reload_library(&mut self, cx: &mut Context<Self>) {
        let _ = cx;
        self.library_folders = self.controller.library_folders();
        let query = self.library_filter.read(cx).value().trim().to_string();
        self.library_items = self
            .controller
            .library_items(self.library_kind_filter, &query);
        self.library_dirty = false;
    }

    pub(crate) fn reload_favorites(&mut self, cx: &mut Context<Self>) {
        let query = self.favorites_filter.read(cx).value().trim().to_string();
        self.favorites = self.controller.favorites(&query);
        self.favorites_dirty = false;
    }

    /// Enter or leave the Mini Player window mode.
    pub(crate) fn toggle_mini_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_mode {
            self.exit_mini_player(window, cx);
        } else {
            self.enter_mini_player(window, cx);
        }
    }

    fn enter_mini_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_mode {
            return;
        }
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.pre_mini_size = Some(window.bounds().size);
        self.pre_mini_sidebar = self.sidebar_visible;
        self.pre_mini_always_on_top = self.always_on_top;
        self.sidebar_visible = false;
        self.open_menu = None;
        self.context_menu = None;
        self.show_stats = false;
        self.hud_hovered = false;
        self.modal = None;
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
            use lumina_platform::window::{AlwaysOnTopOutcome, set_always_on_top};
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
        if let Some(size) = self.pre_mini_size.take() {
            window.resize(size);
        }
        self.sidebar_visible = self.pre_mini_sidebar;
        let restore_pin = self.pre_mini_always_on_top;
        if self.always_on_top != restore_pin {
            use lumina_platform::window::{AlwaysOnTopOutcome, set_always_on_top};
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
            }
        }
        self.controls_visible = true;
        self.last_mouse_activity = Instant::now();
        window.focus(&self.focus_handle, cx);
        self.osd.show(
            i18n::translate(self.locale, Key::MiniPlayerExited),
            Instant::now(),
        );
        cx.notify();
    }

    /// Open the native folder picker and add + scan the selected library folder.
    pub(crate) fn add_library_folder_dialog(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let Some(folder) = lumina_platform::dialog::pick_folder().await else {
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
        self.library_scanning = true;
        cx.notify();
        let fingerprints = self.controller.folder_fingerprints(folder_id);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { scan_library_folder(Path::new(&path), &fingerprints) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.library_scanning = false;
                let locale = this.locale;
                match result {
                    Ok(items) => {
                        let count = items.len();
                        let events = this.controller.apply_library_scan(folder_id, items);
                        this.library_dirty = true;
                        let _ = this.apply_controller_events(events, cx);
                        this.reload_library(cx);
                        this.osd.show(
                            locale.fmt(Key::FolderScanFinished, &[&count.to_string()]),
                            Instant::now(),
                        );
                    }
                    Err(err) => {
                        this.osd.show(
                            locale.fmt(Key::FolderScanFailed, &[&err.to_string()]),
                            Instant::now(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Position shown on the seek bar: drag preview while scrubbing, otherwise
    /// the live playback position.
    pub(crate) fn displayed_position(&self) -> f64 {
        if let Some(preview) = self.seek_preview {
            let duration = self.controller.snapshot().duration;
            (preview * duration).clamp(0.0, duration.max(0.0))
        } else {
            self.controller.snapshot().position
        }
    }

    // ------------------------------------------------------------------
    // Interaction helpers
    // ------------------------------------------------------------------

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

    fn on_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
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

    fn on_stage_click(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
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
                ControllerEvent::Osd(message) => {
                    self.osd.show(message, Instant::now());
                    forced = true;
                }
                ControllerEvent::SleepTimerTriggeredQuit => {
                    forced = true;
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
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // Sliders
    // ------------------------------------------------------------------

    fn on_seek_slider_event(&mut self, event: &SliderEvent, cx: &mut Context<Self>) {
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
                    let duration = self.controller.snapshot().duration;
                    if duration > 0.0 {
                        let target = (*value as f64 / 1000.0).clamp(0.0, 1.0) * duration;
                        let events = self.controller.seek_absolute(target);
                        self.apply_and_show(events, cx);
                    } else {
                        cx.notify();
                    }
                }
            }
        }
    }

    fn on_volume_slider_event(&mut self, event: &SliderEvent, cx: &mut Context<Self>) {
        match event {
            SliderEvent::Change(value) => {
                if let SliderValue::Single(value) = value {
                    self.volume_dragging = true;
                    self.controls_visible = true;
                    self.last_mouse_activity = Instant::now();
                    let events = self.controller.set_volume(*value as f64);
                    self.apply_and_show(events, cx);
                }
            }
            SliderEvent::Release(value) => {
                if let SliderValue::Single(value) = value {
                    self.volume_dragging = false;
                    let events = self.controller.set_volume(*value as f64);
                    self.apply_and_show(events, cx);
                }
            }
        }
    }

    fn sync_sliders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (progress, volume) = {
            let snapshot = self.controller.snapshot();
            (snapshot.progress(), snapshot.volume)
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
    fn install_frame(&mut self, frame: VideoFrame, window: &mut Window) {
        let width = frame.width;
        let height = frame.height;
        if width == 0 || height == 0 {
            return;
        }
        let row_bytes = width as usize * 4;
        let expected = row_bytes * height as usize;
        let pixels = if frame.stride as usize == row_bytes && frame.pixels.len() == expected {
            frame.pixels
        } else {
            let mut compact = vec![0u8; expected];
            for row in 0..height as usize {
                let start = row * frame.stride as usize;
                if start + row_bytes <= frame.pixels.len() {
                    compact[row * row_bytes..(row + 1) * row_bytes]
                        .copy_from_slice(&frame.pixels[start..start + row_bytes]);
                }
            }
            compact
        };
        let Some(buffer) = image::RgbaImage::from_raw(width, height, pixels) else {
            return;
        };
        let render_image = Arc::new(RenderImage::new(SmallVec::from_elem(
            image::Frame::new(buffer),
            1,
        )));
        if let Some(previous) = self.current_frame.replace(render_image) {
            let _ = window.drop_image(previous);
        }
    }

    /// Keep the audio view metadata / artwork in sync with the loaded media.
    /// Returns true when something changed.
    fn sync_audio_view(&mut self, window: &mut Window) -> bool {
        let snapshot = self.controller.snapshot();
        let audio_mode = snapshot
            .metadata
            .as_ref()
            .is_some_and(|meta| !meta.has_video);
        if audio_mode {
            let key = snapshot
                .source
                .as_ref()
                .map(MediaSource::storage_uri)
                .or_else(|| Some(snapshot.title.clone()));
            if self.audio_loaded_key == key && key.is_some() {
                return false;
            }
            self.audio_loaded_key = key;
            if let Some(previous) = self.current_frame.take() {
                let _ = window.drop_image(previous);
            }
            if let Some(previous) = self.audio_artwork.take() {
                let _ = window.drop_image(previous);
            }
            self.audio_metadata = None;
            self.audio_lyrics = None;
            self.last_lyric_index = None;
            self.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
            self.art_url = None;
            self.audio_path = snapshot
                .source
                .as_ref()
                .and_then(|source| source.local_path().map(Path::to_path_buf));
            if let Some(path) = self.audio_path.clone() {
                match extract_audio_metadata(&path) {
                    Ok(metadata) => {
                        if let Some(artwork) = metadata.artwork.as_ref() {
                            self.audio_artwork = decode_artwork(artwork);
                            let uri = snapshot
                                .source
                                .as_ref()
                                .map(MediaSource::storage_uri)
                                .unwrap_or_else(|| path.to_string_lossy().into_owned());
                            match cache_audio_artwork(&uri, artwork) {
                                Ok(cached) => {
                                    let absolute = std::fs::canonicalize(&cached)
                                        .unwrap_or_else(|_| cached.clone());
                                    self.art_url =
                                        Some(format!("file://{}", absolute.to_string_lossy()));
                                }
                                Err(err) => {
                                    tracing::debug!(%err, "failed to cache audio artwork");
                                }
                            }
                        }
                        self.audio_metadata = Some(metadata);
                    }
                    Err(err) => {
                        tracing::debug!(%err, path = %path.display(), "audio metadata unavailable");
                    }
                }
                let embedded_lyrics = self
                    .audio_metadata
                    .as_ref()
                    .and_then(|metadata| metadata.lyrics.clone());
                self.audio_lyrics = load_lyrics_for_audio(&path, embedded_lyrics.as_deref());
                self.show_lyrics = true;
                self.last_lyric_index = None;
                self.lyrics_scroll_handle.set_offset(point(px(0.), px(0.)));
            }
            true
        } else {
            let mut changed = false;
            if self.audio_loaded_key.take().is_some() {
                changed = true;
                self.audio_lyrics = None;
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
            self.audio_path = None;
            changed
        }
    }

    // ------------------------------------------------------------------
    // Seek-bar hover preview & lyrics
    // ------------------------------------------------------------------

    fn install_hover_thumbnail(&mut self, frame: ThumbnailFrame, window: &mut Window) {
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

    fn clear_hover_thumbnail(&mut self, window: &mut Window) {
        if let Some(previous) = self.hover_thumbnail.take() {
            let _ = window.drop_image(previous);
        }
        self.hover_thumbnail_key = None;
    }

    pub(crate) fn clear_seek_hover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.seek_hover.take().is_some()
            || self.hover_thumbnail.is_some()
            || self.hover_thumbnail_request_key.take().is_some();
        if changed {
            self.clear_hover_thumbnail(window);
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
        if !duration.is_finite() || duration <= 0.0 {
            self.clear_seek_hover(window, cx);
            return;
        }
        let fraction = fraction.clamp(0.0, 1.0);
        let position_secs = fraction as f64 * duration;
        self.seek_hover = Some(SeekHover {
            fraction,
            position_secs,
        });

        let target = if self.controller.config().seek_thumbnails && snapshot.has_video {
            snapshot
                .source
                .as_ref()
                .filter(|source| source.local_path().is_some())
                .map(|source| {
                    let uri = source.storage_uri();
                    let bucket = thumbnail_bucket_secs(position_secs, duration);
                    (source.clone(), (uri, bucket))
                })
        } else {
            None
        };

        match target {
            Some((source, key)) => {
                if self.hover_thumbnail_request_key.as_ref() != Some(&key) {
                    self.hover_thumbnail_request_key = Some(key.clone());
                    match self
                        .thumbnail_service
                        .request(&source, position_secs, duration)
                    {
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

    fn handle_thumbnail_result(&mut self, frame: ThumbnailFrame, window: &mut Window) -> bool {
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
        let expected_bucket = thumbnail_bucket_secs(hover.position_secs, duration);
        if expected_bucket != frame.bucket_secs {
            return false;
        }
        self.install_hover_thumbnail(frame, window);
        true
    }

    pub(crate) fn load_lyrics_dialog(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let Some(path) = lumina_platform::dialog::pick_lyrics_file().await else {
                return;
            };
            let lyrics = std::fs::read(&path).ok().and_then(|bytes| {
                let raw = decode_lyrics_bytes(&bytes);
                parse_lrc(&raw, LyricsSource::ManualFile)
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

    fn pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            && (self.seek_hover.is_some()
                || self.hover_thumbnail.is_some()
                || self.hover_thumbnail_request_key.is_some())
        {
            self.seek_hover = None;
            self.hover_thumbnail_request_key = None;
            self.clear_hover_thumbnail(window);
            self.thumbnail_service.cancel_pending();
            dirty = true;
        }

        // 3. Audio metadata / artwork sync and frame release in audio mode.
        if self.sync_audio_view(window) {
            dirty = true;
        }

        // 3b. Follow the active lyric line, scrolling only when it changes.
        let lyric_position = self.controller.snapshot().position;
        let active_lyric = self
            .audio_lyrics
            .as_ref()
            .and_then(|lyrics| lyrics.active_index(lyric_position));
        if active_lyric != self.last_lyric_index {
            self.last_lyric_index = active_lyric;
            if let Some(index) = active_lyric {
                self.lyrics_scroll_handle.scroll_to_item(index);
            }
            dirty = true;
        }

        // 4. OSD expiry.
        if self.osd.tick(now) {
            dirty = true;
        }

        // 5. Auto-hide the HUD after the configured pointer inactivity.
        let hud_auto_hide =
            Duration::from_secs_f32(self.controller.config().appearance.hud_auto_hide_secs);
        if self.controls_visible
            && !self.hud_hovered
            && self.open_menu.is_none()
            && !self.seek_dragging
            && !self.volume_dragging
            && now.duration_since(self.last_mouse_activity) >= hud_auto_hide
        {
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

        // 9. Mirror state to OS integrations (MPRIS2 / idle inhibitor).
        if let Some(platform) = &mut self.platform {
            let artist = self
                .audio_metadata
                .as_ref()
                .and_then(|meta| meta.artist.as_deref());
            let album = self
                .audio_metadata
                .as_ref()
                .and_then(|meta| meta.album.as_deref());
            let art_url = self.art_url.as_deref();
            platform.update(
                self.controller.snapshot(),
                self.controller.playlist(),
                artist,
                album,
                art_url,
            );
        }

        if dirty {
            cx.notify();
        }
    }

    /// Apply a command originating from the desktop (MPRIS2, IPC).
    fn handle_platform_command(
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
            PlatformCommand::SetPositionMicros(micros) => {
                self.controller.seek_absolute(micros as f64 / 1_000_000.0)
            }
            PlatformCommand::SetVolumePercent(percent) => self.controller.set_volume(percent),
            PlatformCommand::SetRate(rate) => self.controller.set_speed(rate),
            PlatformCommand::SetLoopStatus(status) => {
                let mode = match status {
                    PlatformLoopStatus::None => RepeatMode::Off,
                    PlatformLoopStatus::Track => RepeatMode::RepeatOne,
                    PlatformLoopStatus::Playlist => RepeatMode::RepeatAll,
                };
                self.controller.set_repeat_mode(mode)
            }
            PlatformCommand::SetShuffle(shuffle) => {
                if shuffle {
                    if repeat != RepeatMode::Shuffle {
                        self.controller.set_repeat_mode(RepeatMode::Shuffle)
                    } else {
                        Vec::new()
                    }
                } else if repeat == RepeatMode::Shuffle {
                    self.controller.set_repeat_mode(RepeatMode::RepeatAll)
                } else {
                    Vec::new()
                }
            }
            PlatformCommand::OpenUri(uri) => {
                let source = source_from_arg(&uri);
                self.controller.open_source(source)
            }
            PlatformCommand::OpenPaths { paths, enqueue } => {
                let sources: Vec<MediaSource> =
                    paths.iter().map(|raw| source_from_arg(raw)).collect();
                if enqueue {
                    self.controller.enqueue_sources(sources)
                } else if let Some((first, rest)) = sources.split_first() {
                    let mut events = self.controller.open_source(first.clone());
                    if !rest.is_empty() {
                        events.extend(self.controller.enqueue_sources(rest.to_vec()));
                    }
                    events
                } else {
                    Vec::new()
                }
            }
            PlatformCommand::Raise => {
                cx.activate(true);
                Vec::new()
            }
            PlatformCommand::Quit => unreachable!("handled above"),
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

    fn handle_drop_paths(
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
        for path in paths {
            if is_playlist_path(&path) && path.is_file() {
                playlists.push(path);
            } else if path.is_dir() {
                directories.push(path);
            } else if is_subtitle_path(&path) {
                subtitles.push(path);
            } else {
                media_files.push(path);
            }
        }

        let mut events = Vec::new();
        let had_source = self.controller.snapshot().source.is_some();
        let mut media_sources: Vec<MediaSource> = Vec::new();
        for dir in directories {
            for path in find_media_in_dir(&dir) {
                media_sources.push(MediaSource::LocalPath(path));
            }
        }
        for path in media_files {
            media_sources.push(MediaSource::LocalPath(path));
        }

        if media_sources.is_empty() && !playlists.is_empty() {
            for (index, playlist) in playlists.into_iter().enumerate() {
                events.extend(self.controller.import_m3u_file(&playlist, index > 0));
            }
            self.apply_and_show(events, cx);
            return;
        }

        if media_sources.is_empty() {
            if subtitles.is_empty() {
                return;
            }
            if had_source {
                for subtitle in subtitles {
                    events.extend(self.controller.add_external_subtitle(subtitle));
                }
            } else {
                events.push(ControllerEvent::Osd(
                    i18n::translate(self.locale, Key::OpenMediaBeforeSubtitles).to_string(),
                ));
            }
        } else if let Some((first, rest)) = media_sources.split_first() {
            if subtitles.is_empty() {
                events.extend(self.controller.open_source(first.clone()));
            } else {
                events.extend(
                    self.controller
                        .open_source_with_subtitles(first.clone(), subtitles),
                );
            }
            if !rest.is_empty() {
                events.extend(self.controller.enqueue_sources(rest.to_vec()));
            }
            for playlist in playlists {
                events.extend(self.controller.import_m3u_file(&playlist, true));
            }
        }
        self.apply_and_show(events, cx);
    }

    // ------------------------------------------------------------------
    // Keyboard actions
    // ------------------------------------------------------------------

    fn action_toggle_playback(&mut self, cx: &mut Context<Self>) {
        let events = self.controller.toggle_pause();
        self.apply_and_show(events, cx);
    }

    fn action_seek_relative(&mut self, delta: f64, cx: &mut Context<Self>) {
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

    fn action_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn render_stage(&self, cx: &mut Context<Self>) -> AnyElement {
        let snapshot = self.controller.snapshot();
        match snapshot.metadata.as_ref() {
            Some(meta) if meta.has_video => {
                let weak = cx.weak_entity();
                let canvas = video_canvas::video_canvas(
                    self.current_frame.clone(),
                    move |size, window, cx| {
                        let scale = window.scale_factor();
                        let width = (size.width.as_f32() * scale).round().max(0.0) as u32;
                        let height = (size.height.as_f32() * scale).round().max(0.0) as u32;
                        let _ =
                            weak.update(cx, |this, cx| this.note_canvas_size(width, height, cx));
                    },
                );
                div()
                    .id("stage-video")
                    .size_full()
                    .relative()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        this.on_stage_click(event, window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_context_menu(event.position, window, cx);
                        }),
                    )
                    .child(canvas)
                    .into_any_element()
            }
            Some(_) => {
                let active_lyric_index = self
                    .audio_lyrics
                    .as_ref()
                    .and_then(|lyrics| lyrics.active_index(snapshot.position));
                let weak_seek = cx.weak_entity();
                let on_seek_lyric: audio_view::LyricSeekCallback =
                    Rc::new(move |seconds, _window, cx| {
                        let _ = weak_seek.update(cx, |this, cx| {
                            let events = this.controller.seek_absolute(seconds);
                            this.apply_and_show(events, cx);
                        });
                    });
                let weak_toggle = cx.weak_entity();
                let on_toggle_lyrics: audio_view::AudioCallback = Rc::new(move |_window, cx| {
                    let _ = weak_toggle.update(cx, |this, cx| {
                        this.action_toggle_lyrics(cx);
                    });
                });
                let weak_favorite = cx.weak_entity();
                let on_toggle_favorite: audio_view::AudioCallback = Rc::new(move |_window, cx| {
                    let _ = weak_favorite.update(cx, |this, cx| {
                        let events = this.controller.toggle_current_favorite();
                        this.apply_and_show(events, cx);
                    });
                });
                let palette = theme::palette(cx, &self.controller.config().appearance);
                let locale = self.locale;
                let audio_el = audio_view::render_audio_view(AudioViewProps {
                    metadata: self.audio_metadata.as_ref(),
                    artwork: self.audio_artwork.as_ref(),
                    source: snapshot.source.as_ref(),
                    snapshot,
                    lyrics: self.audio_lyrics.as_ref(),
                    show_lyrics: self.show_lyrics,
                    active_lyric_index,
                    lyrics_scroll: &self.lyrics_scroll_handle,
                    on_seek_lyric: Some(on_seek_lyric),
                    on_toggle_lyrics: Some(on_toggle_lyrics),
                    on_toggle_favorite: Some(on_toggle_favorite),
                    palette,
                    locale,
                });
                div()
                    .id("stage-audio")
                    .size_full()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        this.on_stage_click(event, window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_context_menu(event.position, window, cx);
                        }),
                    )
                    .child(audio_el)
                    .into_any_element()
            }
            None if snapshot.source.is_some() => {
                let title = if snapshot.title.trim().is_empty() {
                    i18n::translate(self.locale, Key::Unknown).to_string()
                } else {
                    snapshot.title.clone()
                };
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .bg(rgba(0x05070cff))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(hsla(0.0, 0.0, 1.0, 0.88))
                            .child(self.locale.fmt(Key::LoadingMedia, &[&title])),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(hsla(0.0, 0.0, 1.0, 0.45))
                            .child(i18n::translate(self.locale, Key::PreparingPlayback)),
                    )
                    .into_any_element()
            }
            None => self.render_welcome(cx),
        }
    }

    fn render_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        // After `restore_saved_queue` the queue has a current item but no
        // loaded source yet: offer to continue the last session.
        let restored_title = if self.controller.snapshot().source.is_none() {
            self.controller
                .playlist()
                .current()
                .map(|item| item.title.clone())
                .filter(|title| !title.is_empty())
        } else {
            None
        };

        let open_file = div()
            .id("welcome-open-file")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .px(px(18.))
            .py(px(10.))
            .rounded_lg()
            .bg(linear_gradient(
                135.0,
                linear_color_stop(rgb(0x4f7cff), 0.0),
                linear_color_stop(rgb(0x8b5cf6), 1.0),
            ))
            .text_color(rgba(0xffffffff))
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(|s| s.opacity(0.9))
            .child(div().text_size(px(16.)).child(IconName::FolderOpen))
            .child(i18n::translate(self.locale, Key::WelcomeOpenFile))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_file_dialog(cx);
            }));

        let open_folder = div()
            .id("welcome-open-folder")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .px(px(18.))
            .py(px(10.))
            .rounded_lg()
            .bg(hsla(0.0, 0.0, 1.0, 0.08))
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.16))
            .text_color(rgba(0xffffffe6))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|s| s.bg(hsla(0.0, 0.0, 1.0, 0.14)))
            .child(div().text_size(px(16.)).child(IconName::Folder))
            .child(i18n::translate(self.locale, Key::WelcomeOpenFolder))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_folder_dialog(cx);
            }));

        let open_url = div()
            .id("welcome-open-url")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .px(px(18.))
            .py(px(10.))
            .rounded_lg()
            .bg(hsla(0.0, 0.0, 1.0, 0.08))
            .border_1()
            .border_color(hsla(0.0, 0.0, 1.0, 0.16))
            .text_color(rgba(0xffffffe6))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|s| s.bg(hsla(0.0, 0.0, 1.0, 0.14)))
            .child(div().text_size(px(16.)).child(IconName::Link))
            .child(i18n::translate(self.locale, Key::WelcomeOpenUrl))
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.open_url_modal(window, cx);
            }));

        let mut column = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .max_w(px(540.))
            .text_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(64.))
                    .rounded_2xl()
                    .bg(linear_gradient(
                        135.0,
                        linear_color_stop(rgb(0x5b8cff), 0.0),
                        linear_color_stop(rgb(0xa855f7), 1.0),
                    ))
                    .text_size(px(34.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(0xffffffff))
                    .child("L"),
            )
            .child(
                div()
                    .text_size(px(34.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(0xffffffff))
                    .child(i18n::translate(self.locale, Key::AppName)),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(hsla(0.0, 0.0, 1.0, 0.62))
                    .child(i18n::translate(self.locale, Key::WelcomeTagline)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(10.))
                    .pt(px(8.))
                    .child(open_file)
                    .child(open_folder)
                    .child(open_url),
            );
        if let Some(title) = restored_title {
            column = column.child(
                div()
                    .mt(px(4.))
                    .px(px(14.))
                    .py(px(8.))
                    .rounded_lg()
                    .bg(hsla(0.0, 0.0, 1.0, 0.06))
                    .border_1()
                    .border_color(hsla(0.0, 0.0, 1.0, 0.10))
                    .text_size(px(12.))
                    .text_color(hsla(0.0, 0.0, 1.0, 0.7))
                    .child(self.locale.fmt(Key::WelcomeLastSession, &[&title])),
            );
        }

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(linear_gradient(
                135.0,
                linear_color_stop(rgb(0x0a0f1e), 0.0),
                linear_color_stop(rgb(0x1a1030), 1.0),
            ))
            .child(column)
            .into_any_element()
    }

    // ------------------------------------------------------------------
    // Shutdown
    // ------------------------------------------------------------------

    /// Persist position/queue/preferences and stop the backend. Idempotent.
    pub(crate) fn shutdown(&mut self, window: Option<&mut Window>) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        if let Some(window) = window.as_deref()
            && !window.is_fullscreen()
        {
            let size = if self.mini_mode {
                self.pre_mini_size
            } else {
                // Preserve normal window dimensions when exiting from mini mode.
                Some(window.bounds().size)
            };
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
        }
        self.thumbnail_service.shutdown();
        self.controller.shutdown();
    }
}

impl Drop for PlayerView {
    fn drop(&mut self) {
        self.controller.shutdown();
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep the audio view state fresh even before the pump's first tick.
        self.sync_audio_view(window);

        let snapshot = self.snapshot();
        let controls_visible = self.controls_visible;
        let sidebar_visible = self.sidebar_visible;
        let palette = theme::palette(cx, &self.controller.config().appearance);
        let mini_mode = self.mini_mode;

        let mini_el = mini_mode.then(|| mini_player::render_mini_player(self, cx));
        let stage = if mini_mode {
            div().into_any_element()
        } else {
            self.render_stage(cx)
        };
        let title_bar = if controls_visible && !mini_mode {
            Some(controls::render_title_bar(self, cx))
        } else {
            None
        };
        let hud = if controls_visible && !mini_mode {
            Some(controls::render_hud(self, cx))
        } else {
            None
        };
        let menu = if mini_mode {
            None
        } else {
            controls::render_menu(self, cx)
        };
        let mono_font = cx.theme().mono_font_family.to_string();
        let ui_font = cx.theme().font_family.to_string();
        let stats = if self.show_stats && !mini_mode {
            Some(stats_overlay::render_stats_overlay(
                &snapshot,
                &mono_font,
                &palette,
                self.locale,
            ))
        } else {
            None
        };
        let osd_el = self
            .osd
            .message()
            .map(|message| render_osd(message, &palette).into_any_element());
        let sidebar_el = if sidebar_visible && !mini_mode {
            Some(sidebar::render_sidebar(self, cx))
        } else {
            None
        };
        let modal_el = modals::render_modal(self, cx);
        let context_menu_el = if mini_mode {
            None
        } else {
            self.context_menu.as_ref().map(|menu| {
                context_menu::render_context_menu(self, menu, window.viewport_size(), cx)
            })
        };
        let buffering = snapshot.buffering.then(|| {
            let label = match snapshot.buffering_percent {
                Some(percent) => self
                    .locale
                    .fmt(Key::BufferingPercent, &[&percent.to_string()]),
                None => i18n::translate(self.locale, Key::Buffering).to_string(),
            };
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .px(px(16.))
                        .py(px(8.))
                        .rounded_full()
                        .bg(palette.osd_bg)
                        .border_1()
                        .border_color(palette.accent_border)
                        .shadow_lg()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(hsla(0.0, 0.0, 1.0, 0.94))
                        .child(label),
                )
                .into_any_element()
        });

        div()
            .id("lumina-player-root")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(0x000000))
            .text_color(rgba(0xffffffff))
            .font_family(ui_font)
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| {
                this.on_mouse_activity(cx);
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                this.on_scroll(event, cx);
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.modal.is_some() && matches!(event.keystroke.key.as_str(), "escape" | "esc")
                {
                    this.close_modal(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_drop(
                cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    this.handle_drop_paths(paths.paths().to_vec(), window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &TogglePlayback, _, cx| {
                this.action_toggle_playback(cx);
            }))
            .on_action(cx.listener(|this, _: &SeekBackward, _, cx| {
                this.action_seek_relative(-5.0, cx);
            }))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| {
                this.action_seek_relative(5.0, cx);
            }))
            .on_action(cx.listener(|this, _: &SeekBackwardLarge, _, cx| {
                this.action_seek_relative(-30.0, cx);
            }))
            .on_action(cx.listener(|this, _: &SeekForwardLarge, _, cx| {
                this.action_seek_relative(30.0, cx);
            }))
            .on_action(cx.listener(|this, _: &VolumeUp, _, cx| {
                let events = this
                    .controller
                    .adjust_volume(lumina_core::backend::VOLUME_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| {
                let events = this
                    .controller
                    .adjust_volume(-lumina_core::backend::VOLUME_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleMute, _, cx| {
                let events = this.controller.toggle_mute();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleFullscreen, window, cx| {
                this.action_toggle_fullscreen(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ExitFullscreen, window, cx| {
                this.action_exit(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SpeedDown, _, cx| {
                let events = this
                    .controller
                    .adjust_speed(-lumina_core::backend::SPEED_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SpeedUp, _, cx| {
                let events = this
                    .controller
                    .adjust_speed(lumina_core::backend::SPEED_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SpeedReset, _, cx| {
                let events = this.controller.reset_speed();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleSubtitle, _, cx| {
                let events = this.controller.cycle_subtitle_track();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleSecondarySubtitle, _, cx| {
                let events = this.controller.cycle_secondary_subtitle_track();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleAudio, _, cx| {
                let events = this.controller.cycle_audio_track();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubtitleDelayDown, _, cx| {
                let step = this.controller.config().subtitles.delay_step;
                let events = this.controller.adjust_subtitle_delay(-step);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubtitleDelayUp, _, cx| {
                let step = this.controller.config().subtitles.delay_step;
                let events = this.controller.adjust_subtitle_delay(step);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleStats, _, cx| {
                this.action_toggle_stats(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.toggle_sidebar(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenFile, _, cx| {
                this.open_file_dialog(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenUrl, window, cx| {
                this.open_url_modal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings_modal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTrack, _, cx| {
                let events = this.controller.next_track();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousTrack, _, cx| {
                let events = this.controller.previous_track();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ChapterPrev, _, cx| {
                let events = this.controller.previous_chapter();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ChapterNext, _, cx| {
                let events = this.controller.next_chapter();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &AbLoop, _, cx| {
                let events = this.controller.cycle_ab_loop();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &AbLoopClear, _, cx| {
                let events = this.controller.clear_ab_loop();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &Screenshot, _, cx| {
                let events = this.controller.take_screenshot(ScreenshotMode::Subtitles);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ScreenshotVideo, _, cx| {
                let events = this.controller.take_screenshot(ScreenshotMode::Video);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &FrameStepForward, _, cx| {
                let events = this.controller.frame_step_forward();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &FrameStepBackward, _, cx| {
                let events = this.controller.frame_step_backward();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &AudioDelayDown, _, cx| {
                let events = this
                    .controller
                    .adjust_audio_delay(-lumina_core::backend::AUDIO_DELAY_STEP_SECS);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &AudioDelayUp, _, cx| {
                let events = this
                    .controller
                    .adjust_audio_delay(lumina_core::backend::AUDIO_DELAY_STEP_SECS);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &RotateVideo, _, cx| {
                let events = this.controller.rotate_video();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleAlwaysOnTop, window, cx| {
                this.toggle_always_on_top(window, cx);
            }))
            .on_action(cx.listener(|this, _: &AddBookmark, _, cx| {
                let events = this.controller.add_bookmark(None);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleBookmarks, _, cx| {
                this.toggle_menu(MenuKind::Bookmarks, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleLyrics, _, cx| {
                this.action_toggle_lyrics(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleMiniPlayer, window, cx| {
                this.toggle_mini_player(window, cx);
            }))
            .on_action(cx.listener(|this, _: &GlobalSearch, window, cx| {
                this.open_global_search_modal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleFavorite, _, cx| {
                let events = this.controller.toggle_current_favorite();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                let events = this.controller.adjust_video_zoom(VIDEO_ZOOM_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                let events = this.controller.adjust_video_zoom(-VIDEO_ZOOM_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| {
                let events = this.controller.reset_video_zoom();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleDeinterlace, _, cx| {
                let events = this.controller.cycle_deinterlace();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubtitleScaleUp, _, cx| {
                let events = this.controller.adjust_subtitle_scale(0.1);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubtitleScaleDown, _, cx| {
                let events = this.controller.adjust_subtitle_scale(-0.1);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSleepTimer, _, cx| {
                this.toggle_menu(MenuKind::SleepTimer, cx);
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                this.shutdown(Some(window));
                window.remove_window();
                cx.quit();
            }))
            .child(if mini_mode {
                div()
                    .key_context("LuminaPlayer")
                    .track_focus(&self.focus_handle)
                    .size_full()
                    .relative()
                    .overflow_hidden()
                    .children(mini_el)
                    .children(osd_el)
                    .children(buffering)
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_row()
                    .size_full()
                    .relative()
                    .child(
                        div()
                            .key_context("LuminaPlayer")
                            .track_focus(&self.focus_handle)
                            .relative()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .overflow_hidden()
                            .child(stage)
                            .children(title_bar)
                            .children(hud)
                            .children(menu)
                            .children(stats)
                            .children(osd_el)
                            .children(buffering),
                    )
                    .children(sidebar_el)
                    .into_any_element()
            })
            .children(context_menu_el)
            .children(modal_el)
            .children(if window.is_fullscreen() {
                Vec::new()
            } else {
                resize_handles()
            })
    }
}

/// Invisible window-edge resize handles for the borderless client-side
/// decorated window (Wayland/X11 interactive resize).
fn resize_handles() -> Vec<AnyElement> {
    use gpui::ResizeEdge;
    let edge = |id: &'static str, edge: ResizeEdge| -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, _| {
                window.start_window_resize(edge);
            })
    };
    vec![
        edge("resize-top", ResizeEdge::Top)
            .absolute()
            .top_0()
            .left(px(8.))
            .right(px(8.))
            .h(px(5.))
            .cursor_ns_resize()
            .into_any_element(),
        edge("resize-bottom", ResizeEdge::Bottom)
            .absolute()
            .bottom_0()
            .left(px(8.))
            .right(px(8.))
            .h(px(5.))
            .cursor_ns_resize()
            .into_any_element(),
        edge("resize-left", ResizeEdge::Left)
            .absolute()
            .left_0()
            .top(px(8.))
            .bottom(px(8.))
            .w(px(5.))
            .cursor_ew_resize()
            .into_any_element(),
        edge("resize-right", ResizeEdge::Right)
            .absolute()
            .right_0()
            .top(px(8.))
            .bottom(px(8.))
            .w(px(5.))
            .cursor_ew_resize()
            .into_any_element(),
        edge("resize-top-left", ResizeEdge::TopLeft)
            .absolute()
            .top_0()
            .left_0()
            .size(px(10.))
            .cursor_nwse_resize()
            .into_any_element(),
        edge("resize-top-right", ResizeEdge::TopRight)
            .absolute()
            .top_0()
            .right_0()
            .size(px(10.))
            .cursor_nesw_resize()
            .into_any_element(),
        edge("resize-bottom-left", ResizeEdge::BottomLeft)
            .absolute()
            .bottom_0()
            .left_0()
            .size(px(10.))
            .cursor_nesw_resize()
            .into_any_element(),
        edge("resize-bottom-right", ResizeEdge::BottomRight)
            .absolute()
            .bottom_0()
            .right_0()
            .size(px(10.))
            .cursor_nwse_resize()
            .into_any_element(),
    ]
}

fn rgb(hex: u32) -> gpui::Rgba {
    gpui::rgb(hex)
}
