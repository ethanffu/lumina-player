//! Main player view: composes the video canvas / audio view, HUD, OSD,
//! diagnostics overlay, sidebar, menus, keybindings and the backend event pump.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use gpui::prelude::*;
use gpui::{
    AnyElement, AppContext, Bounds, ClickEvent, Context, FocusHandle, FontWeight, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Render, RenderImage, ScrollEvent,
    ScrollHandle, Size, StatefulInteractiveElement, Styled, Subscription, UniformListScrollHandle,
    Window, WindowAppearance, div, hsla, linear_color_stop, linear_gradient, point, px, rgba,
};
use gpui_component::ActiveTheme as _;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit_assets::IconName;
use lumina_backend_mpv::{
    FrameExchange, ThumbnailFrame, ThumbnailService, VideoFrame, VideoProbeWorker,
    thumbnail_bucket_secs,
};
use lumina_core::{
    AppThemeMode, AudioMetadata, BackendFeature, ControllerEvent, FavoriteEntry, HistoryEntry,
    LibraryFolder, LibraryItem, LibrarySortBy, Lyrics, LyricsSource, MediaKind, MediaSource,
    OsdMessage, PlaybackController, PlaybackEvent, PlaybackStatus, PlaylistItem, PlaylistRecord,
    RepeatMode, ScreenshotMode, SmartPlaylistKind, VIDEO_ZOOM_STEP, cache_audio_artwork,
    decode_lyrics_bytes, extract_audio_metadata, is_playlist_path, is_subtitle_path,
    load_lyrics_for_audio, parse_lrc, scan_library_folder,
};
use lumina_platform::{
    LoopStatus as PlatformLoopStatus, PlatformBridge, PlatformCommand, source_from_arg,
};
use smallvec::SmallVec;

use crate::audio_view::{self, AudioViewProps};
use crate::capabilities;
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
use crate::transcript_panel::TranscriptSearchCache;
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
    /// Track-relative position shown in the preview card.
    pub position_secs: f64,
    /// Absolute position in the backing media file used for thumbnails.
    pub absolute_position_secs: f64,
}

/// Track-relative progress fraction for timeline widgets.
pub(crate) fn display_progress(snapshot: &lumina_core::PlayerSnapshot) -> f32 {
    let duration = snapshot.display_duration();
    if duration.is_finite() && duration > 0.0 {
        (snapshot.display_position() / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

/// A manually dropped `.lrc` waiting to attach to the exact source being
/// opened. Bound to the source storage key so later track switches, stops or
/// failed opens cannot apply it to unrelated media.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingDropLyrics {
    source_key: String,
    path: PathBuf,
}

/// Stable identity for one embedded subtitle extraction request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EmbeddedTranscriptKey {
    pub(crate) media_path: PathBuf,
    pub(crate) media_generation: u64,
    pub(crate) track_id: i64,
    pub(crate) stream_ordinal: usize,
}

/// Active embedded local subtitle track suitable for transcript extraction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EmbeddedTranscriptTarget {
    pub(crate) key: EmbeddedTranscriptKey,
    pub(crate) media_path: PathBuf,
    pub(crate) track_id: i64,
    pub(crate) stream_ordinal: usize,
    pub(crate) codec: Option<String>,
}

impl EmbeddedTranscriptTarget {
    pub(crate) fn is_extractable(&self) -> bool {
        lumina_core::is_extractable_text_subtitle_codec(self.codec.as_deref())
    }
}

/// Background extraction status for the current embedded subtitle target.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum EmbeddedTranscriptStatus {
    #[default]
    Idle,
    Extracting,
    FfmpegMissing,
    Failed(String),
}

/// User-visible state for the Transcript panel when no document is ready yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EmbeddedTranscriptViewState {
    Unsupported,
    Extracting,
    FfmpegMissing,
    Failed(String),
    ReadyToExtract,
}

pub(crate) fn embedded_transcript_view_state(
    target: &EmbeddedTranscriptTarget,
    key_matches: bool,
    status: &EmbeddedTranscriptStatus,
) -> EmbeddedTranscriptViewState {
    if !target.is_extractable() {
        return EmbeddedTranscriptViewState::Unsupported;
    }
    if !key_matches {
        return EmbeddedTranscriptViewState::ReadyToExtract;
    }
    match status {
        EmbeddedTranscriptStatus::Idle => EmbeddedTranscriptViewState::ReadyToExtract,
        EmbeddedTranscriptStatus::Extracting => EmbeddedTranscriptViewState::Extracting,
        EmbeddedTranscriptStatus::FfmpegMissing => EmbeddedTranscriptViewState::FfmpegMissing,
        EmbeddedTranscriptStatus::Failed(message) => {
            EmbeddedTranscriptViewState::Failed(message.clone())
        }
    }
}

pub(crate) fn current_embedded_transcript_target(
    controller: &PlaybackController,
) -> Option<EmbeddedTranscriptTarget> {
    let snapshot = controller.snapshot();
    let source = snapshot.source.as_ref()?;
    let media_path = source.local_path()?.to_path_buf();
    let track_id = snapshot.active_subtitle_track?;
    let track = snapshot.subtitle_tracks.iter().find(|track| {
        track.id == track_id
            && track.track_type == lumina_core::TrackType::Subtitle
            && !track.external
    })?;
    let stream_ordinal = controller.embedded_subtitle_stream_ordinal(track_id)?;
    Some(EmbeddedTranscriptTarget {
        key: EmbeddedTranscriptKey {
            media_path: media_path.clone(),
            media_generation: controller.embedded_subtitle_media_generation(),
            track_id,
            stream_ordinal,
        },
        media_path,
        track_id,
        stream_ordinal,
        codec: track.codec.clone(),
    })
}

const VIEWPORT_DEBOUNCE: Duration = Duration::from_millis(120);
/// Initial/step row page size for the filtered Library tab; the `Load more`
/// action pages beyond this limit instead of hiding items past 500.
pub(crate) const LIBRARY_PAGE_SIZE: usize = 500;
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
    pub(crate) title_bar_hovered: bool,
    pub(crate) mini_player_hovered: bool,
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
    pub(crate) continue_watching: Vec<HistoryEntry>,
    pub(crate) history_filter: gpui::Entity<InputState>,
    _history_filter_subscription: Subscription,
    pub(crate) saved_playlists: Vec<PlaylistRecord>,
    saved_playlists_dirty: bool,
    pub(crate) expanded_playlist: Option<i64>,
    pub(crate) expanded_playlist_items: Vec<PlaylistItem>,
    pub(crate) smart_playlists: Vec<sidebar::SmartPlaylistState>,
    pub(crate) custom_smart_playlists: Vec<sidebar::CustomSmartPlaylistState>,
    pub(crate) smart_playlists_expanded: bool,
    pub(crate) queue_filter: gpui::Entity<InputState>,
    _queue_filter_subscription: Subscription,
    pub(crate) library_folders: Vec<LibraryFolder>,
    pub(crate) library_items: Vec<LibraryItem>,
    pub(crate) library_kind_filter: Option<MediaKind>,
    pub(crate) library_sort: LibrarySortBy,
    pub(crate) library_filter: gpui::Entity<InputState>,
    _library_filter_subscription: Subscription,
    pub(crate) library_dirty: bool,
    pub(crate) library_scan_count: usize,
    pub(crate) library_pending_rescans: std::collections::HashSet<i64>,
    pub(crate) library_total_count: usize,
    pub(crate) library_has_more: bool,
    library_page_limit: usize,
    library_query_signature: Option<String>,
    // --- Library Watch, Grid, Gestures & Tray ---
    pub(crate) library_grid: crate::library_grid::LibraryGridState,
    pub(crate) library_tags: Vec<String>,
    pub(crate) library_watched_uris: std::collections::HashSet<String>,
    pub(crate) library_progress: std::collections::HashMap<String, f32>,
    pub(crate) library_item_tags: std::collections::HashMap<String, Vec<String>>,
    pub(crate) library_tag_input: gpui::Entity<InputState>,
    _library_tag_input_subscription: Subscription,
    // --- Background video metadata probe worker ---
    video_probe_worker: Option<VideoProbeWorker>,
    video_probe_queue: probe_queue::VideoProbeQueue,
    /// Equalizer preset staged from the Settings modal; applied only on Save.
    pub(crate) settings_eq_draft: Option<lumina_core::AudioEqualizer>,
    pub(crate) stage_gestures: crate::gestures::StageGestures,
    pub(crate) window_hidden_in_tray: bool,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    niri_parked_window: Option<lumina_platform::niri::ParkedWindow>,
    _window_activation_subscription: Subscription,
    last_notified_source: Option<String>,
    last_watched_folders: Vec<PathBuf>,
    pub(crate) favorites: Vec<FavoriteEntry>,
    pub(crate) favorite_uris: std::collections::HashSet<String>,
    pub(crate) favorites_filter: gpui::Entity<InputState>,
    _favorites_filter_subscription: Subscription,
    favorites_dirty: bool,
    pub(crate) modal: Option<Modal>,
    pub(crate) open_url_modal_token: u64,
    pub(crate) stage_click_token: u64,
    pub(crate) show_stats: bool,
    pub(crate) always_on_top: bool,
    pub(crate) mini_mode: bool,
    pre_mini_size: Option<Size<gpui::Pixels>>,
    pre_mini_sidebar: bool,
    pre_mini_always_on_top: bool,
    pub(crate) mini_seek_bounds: Rc<Cell<Bounds<gpui::Pixels>>>,
    pub(crate) mini_seek_dragging: bool,
    pub(crate) locale: Locale,
    platform: Option<PlatformBridge>,
    platform_rx: Option<Receiver<PlatformCommand>>,

    pub(crate) audio_metadata: Option<AudioMetadata>,
    pub(crate) audio_artwork: Option<Arc<RenderImage>>,
    pub(crate) art_url: Option<String>,
    audio_loaded_key: Option<String>,
    pub(crate) audio_path: Option<PathBuf>,
    pending_drop_lyrics: Option<PendingDropLyrics>,
    pub(crate) audio_lyrics: Option<Lyrics>,
    pub(crate) audio_load_token: u64,
    pub(crate) audio_metadata_revision: u64,
    pub(crate) audio_lyrics_revision: u64,
    pub(crate) show_lyrics: bool,
    // --- Audiophile Engine ---
    pub(crate) lyrics_fetching: bool,
    pub(crate) lyrics_fetch_token: u64,
    pub(crate) last_lyric_index: Option<usize>,
    lyrics_scroll_handle: ScrollHandle,

    last_appearance: WindowAppearance,
    last_window_title: String,
    pending_viewport: Option<(u32, u32)>,
    last_viewport_sent: Option<(u32, u32)>,
    viewport_token: u64,
    last_sleep_tick: Instant,
    shut_down: bool,
    // --- Audio Visuals, Tags & Groups ---
    pub(crate) audio_exchange: lumina_core::AudioAnalysisExchange,
    pub(crate) audio_analysis_seen: u64,
    pub(crate) audio_analysis_frame: lumina_core::AnalysisFrame,
    pub(crate) audio_backdrop: Option<lumina_core::ArtworkColors>,
    pub(crate) library_grouping: crate::library_groups::LibraryGrouping,
    pub(crate) expanded_library_group: Option<String>,
    // --- Subtitle Study Tools ---
    pub(crate) transcript_filter: gpui::Entity<InputState>,
    _transcript_filter_subscription: Subscription,
    pub(crate) transcript_scroll_handle: UniformListScrollHandle,
    pub(crate) transcript_search_cache: RefCell<TranscriptSearchCache>,
    pub(crate) last_active_transcript_cue: Option<usize>,
    pub(crate) pending_subtitle_search_modal: bool,
    pub(crate) subtitle_search_generation: u64,
    pub(crate) subtitle_operation_token: u64,
    pub(crate) embedded_transcript_token: u64,
    pub(crate) embedded_transcript_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) embedded_transcript_key: Option<EmbeddedTranscriptKey>,
    pub(crate) embedded_transcript_status: EmbeddedTranscriptStatus,
    pub(crate) embedded_transcript_ffmpeg_setting: Option<PathBuf>,
    pub(crate) embedded_transcript_ffmpeg_checked: bool,
    // --- Video Crop, Export & Danmaku ---
    pub(crate) danmaku: crate::danmaku_overlay::DanmakuOverlayState,
    pub(crate) danmaku_load_token: u64,
    pub(crate) active_export_cancels: Vec<Arc<std::sync::atomic::AtomicBool>>,
    // --- Profiles & Workflow ---
    pub(crate) hold_space: hold_speed::HoldSpaceState,
    _hold_interceptor: Subscription,
}

mod actions;
pub(crate) use actions::plan_fullscreen_toggle;
mod probe_queue;
mod pump;
// --- Profiles & Workflow ---
mod hold_speed;
mod welcome_shelf;

impl PlayerView {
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
        let initial_capabilities = controller.snapshot().capabilities.clone();
        let (volume_min, volume_max) = capabilities::effective_volume_range(&initial_capabilities);
        let initial_volume = capabilities::clamp_volume_for_capabilities(
            &initial_capabilities,
            controller.snapshot().volume,
        ) as f32;
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(volume_min as f32)
                .max(volume_max as f32)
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
        let library_filter_sub =
            cx.subscribe(&library_filter, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.reload_library(cx);
                }
                cx.notify();
            });
        let favorites_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::translate(
                initial_locale,
                Key::SearchFavoritesPlaceholder,
            ))
        });
        let favorites_filter_sub =
            cx.subscribe(&favorites_filter, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.reload_favorites(cx);
                }
                cx.notify();
            });
        // --- Subtitle Study Tools ---
        let transcript_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(i18n::translate(
                initial_locale,
                Key::TranscriptSearchPlaceholder,
            ))
        });
        let transcript_filter_sub = cx.subscribe(
            &transcript_filter,
            |_this, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify();
            },
        );
        // --- Library Watch, Grid, Gestures & Tray ---
        let library_tag_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::translate(initial_locale, Key::LibraryTagPlaceholder))
        });
        let library_tag_input_sub = cx.subscribe_in(
            &library_tag_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit_library_tag(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );

        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| {
                if this.shut_down {
                    return true;
                }
                let tray_available = this
                    .platform
                    .as_ref()
                    .is_some_and(PlatformBridge::tray_watcher_active);
                match actions::close_request_action(
                    this.controller.config().appearance.close_to_tray,
                    tray_available,
                ) {
                    actions::CloseRequest::HideToTray => {
                        this.hide_to_tray(window, cx);
                        false
                    }
                    actions::CloseRequest::Exit => {
                        this.shutdown(Some(window));
                        true
                    }
                }
            })
            .unwrap_or(true)
        });
        let window_activation_subscription =
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() && this.window_hidden_in_tray {
                    this.window_hidden_in_tray = false;
                    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
                    {
                        this.niri_parked_window = None;
                    }
                    cx.notify();
                }
            });

        // --- Profiles & Workflow ---
        let weak_hold = cx.weak_entity();
        let hold_interceptor = cx.intercept_keystrokes(move |event, window, cx| {
            let handled = weak_hold
                .update(cx, |this, cx| {
                    this.handle_hold_space_key_down(&event.keystroke, window, cx)
                })
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        });

        let continue_watching = controller.recent_in_progress(4);
        let favorite_uris = sidebar::favorite_uri_set(controller.favorites(""));
        let video_probe_worker = capabilities::video_probe_available()
            .then(|| VideoProbeWorker::start(controller.config().export.ffmpeg_path.clone()));
        let mut view = Self {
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
            title_bar_hovered: false,
            mini_player_hovered: false,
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
            continue_watching,
            history_filter,
            _history_filter_subscription: history_filter_sub,
            saved_playlists: Vec::new(),
            saved_playlists_dirty: true,
            expanded_playlist: None,
            expanded_playlist_items: Vec::new(),
            smart_playlists: Vec::new(),
            custom_smart_playlists: Vec::new(),
            smart_playlists_expanded: true,
            queue_filter,
            _queue_filter_subscription: queue_filter_sub,
            library_folders: Vec::new(),
            library_items: Vec::new(),
            library_kind_filter: None,
            library_sort: LibrarySortBy::TitleAsc,
            library_filter,
            _library_filter_subscription: library_filter_sub,
            library_dirty: true,
            library_scan_count: 0,
            library_pending_rescans: std::collections::HashSet::new(),
            library_total_count: 0,
            library_has_more: false,
            library_page_limit: LIBRARY_PAGE_SIZE,
            library_query_signature: None,
            // --- Library Watch, Grid, Gestures & Tray ---
            library_grid: crate::library_grid::LibraryGridState::new(),
            library_tags: Vec::new(),
            library_watched_uris: std::collections::HashSet::new(),
            library_progress: std::collections::HashMap::new(),
            library_item_tags: std::collections::HashMap::new(),
            library_tag_input,
            _library_tag_input_subscription: library_tag_input_sub,
            // --- Background video metadata probe worker ---
            video_probe_worker,
            video_probe_queue: probe_queue::VideoProbeQueue::new(),
            settings_eq_draft: None,
            stage_gestures: crate::gestures::StageGestures::default(),
            window_hidden_in_tray: false,
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            niri_parked_window: None,
            _window_activation_subscription: window_activation_subscription,
            last_notified_source: None,
            last_watched_folders: Vec::new(),
            favorites: Vec::new(),
            favorite_uris,
            favorites_filter,
            _favorites_filter_subscription: favorites_filter_sub,
            favorites_dirty: true,
            modal: None,
            open_url_modal_token: 0,
            stage_click_token: 0,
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
            mini_seek_dragging: false,
            locale: initial_locale,
            platform,
            platform_rx,
            audio_metadata: None,
            audio_artwork: None,
            art_url: None,
            audio_loaded_key: None,
            audio_path: None,
            pending_drop_lyrics: None,
            audio_lyrics: None,
            audio_load_token: 0,
            audio_metadata_revision: 0,
            audio_lyrics_revision: 0,
            show_lyrics: true,
            // --- Audiophile Engine ---
            lyrics_fetching: false,
            lyrics_fetch_token: 0,
            last_lyric_index: None,
            lyrics_scroll_handle: ScrollHandle::new(),
            last_appearance: window.appearance(),
            last_window_title: String::new(),
            pending_viewport: None,
            last_viewport_sent: None,
            viewport_token: 0,
            last_sleep_tick: Instant::now(),
            shut_down: false,
            // --- Audio Visuals, Tags & Groups ---
            audio_exchange: lumina_core::AudioAnalysisExchange::new(),
            audio_analysis_seen: 0,
            audio_analysis_frame: lumina_core::AnalysisFrame::default(),
            audio_backdrop: None,
            library_grouping: crate::library_groups::LibraryGrouping::Items,
            expanded_library_group: None,
            // --- Subtitle Study Tools ---
            transcript_filter,
            _transcript_filter_subscription: transcript_filter_sub,
            transcript_scroll_handle: UniformListScrollHandle::new(),
            transcript_search_cache: RefCell::new(TranscriptSearchCache::default()),
            last_active_transcript_cue: None,
            pending_subtitle_search_modal: false,
            subtitle_search_generation: 0,
            subtitle_operation_token: 0,
            embedded_transcript_token: 0,
            embedded_transcript_cancel: None,
            embedded_transcript_key: None,
            embedded_transcript_status: EmbeddedTranscriptStatus::Idle,
            embedded_transcript_ffmpeg_setting: None,
            embedded_transcript_ffmpeg_checked: false,
            // --- Video Crop, Export & Danmaku ---
            danmaku: crate::danmaku_overlay::DanmakuOverlayState::new(),
            danmaku_load_token: 0,
            active_export_cancels: Vec::new(),
            // --- Profiles & Workflow ---
            hold_space: hold_speed::HoldSpaceState::default(),
            _hold_interceptor: hold_interceptor,
        };

        focus_handle.focus(window, cx);
        view.sync_library_watcher();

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

    /// True when the active playback backend declares `feature`.
    pub(crate) fn supports_feature(&self, feature: BackendFeature) -> bool {
        capabilities::supports_feature(&self.controller.snapshot().capabilities, feature)
    }

    // --- Audio Visuals, Tags & Groups ---
    /// Attach the backend's lock-light audio analysis exchange to this view.
    pub fn set_audio_analysis(&mut self, exchange: lumina_core::AudioAnalysisExchange) {
        self.audio_analysis_seen = exchange.generation();
        self.audio_analysis_frame = lumina_core::AnalysisFrame::default();
        self.audio_exchange = exchange;
    }

    pub(crate) fn current_frame(&self) -> Option<Arc<RenderImage>> {
        self.current_frame.clone()
    }

    /// Restart the background probe worker after the configured ffmpeg binary
    /// changes, shutting down the old worker and retrying queued/failed probes
    /// with the new binary.
    pub(crate) fn restart_video_probe_worker(&mut self, ffmpeg_path: Option<PathBuf>) {
        if let Some(worker) = self.video_probe_worker.take() {
            worker.shutdown();
        }
        self.video_probe_worker =
            capabilities::video_probe_available().then(|| VideoProbeWorker::start(ffmpeg_path));
        self.video_probe_queue = probe_queue::VideoProbeQueue::new();
    }

    fn render_skip_pill(
        &self,
        palette: crate::theme::UiPalette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.mini_mode {
            return None;
        }
        let prompt = self.controller.snapshot().active_skip_prompt.clone()?;
        let locale = self.locale;
        let label = i18n::skip_chapter_kind_label(locale, prompt.kind);
        let title = if prompt.chapter_title.trim().is_empty() {
            String::new()
        } else {
            prompt.chapter_title.clone()
        };
        let hint_chord = display_chord_for(self.controller.config(), "skip_chapter")
            .unwrap_or_else(|| display_chord("g"));
        let hint = locale.fmt(Key::SkipChapterHint, &[&hint_chord]);
        div()
            .id("floating-skip-pill")
            .absolute()
            .bottom(px(118.))
            .right(px(18.))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(8.))
            .rounded_xl()
            .bg(palette.menu_bg)
            .border_1()
            .border_color(palette.accent_border)
            .shadow_2xl()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.accent)
                            .child(label),
                    )
                    .when(!title.is_empty(), |el| {
                        el.child(
                            div()
                                .max_w(px(190.))
                                .truncate()
                                .text_size(px(10.5))
                                .text_color(controls::TEXT_MUTED)
                                .child(title),
                        )
                    }),
            )
            .child(
                div()
                    .px(px(6.))
                    .py(px(2.))
                    .rounded_md()
                    .bg(hsla(0.0, 0.0, 1.0, 0.10))
                    .text_size(px(10.))
                    .text_color(controls::TEXT_MUTED)
                    .child(hint),
            )
            .child(
                div()
                    .id("floating-skip-pill-action")
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(28.))
                    .px(px(9.))
                    .rounded_md()
                    .bg(palette.accent_solid)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xffffffff))
                    .cursor_pointer()
                    .hover(move |style| style.bg(palette.accent_solid_hover))
                    .child(label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.skip_active_chapter();
                        this.apply_and_show(events, cx);
                    })),
            )
            .child(
                div()
                    .id("floating-skip-pill-dismiss")
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(24.))
                    .px(px(8.))
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(controls::TEXT)
                    .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.16)))
                    .child(i18n::translate(locale, Key::Dismiss))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        let events = this.controller.dismiss_skip_prompt();
                        this.apply_and_show(events, cx);
                    })),
            )
            .into_any_element()
            .into()
    }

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
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                            if event.click_count >= 2 {
                                this.cancel_pending_stage_click();
                            }
                        }),
                    )
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        this.on_stage_click(event, window, cx);
                    }))
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                        this.on_stage_scroll(event, window, cx);
                    }))
                    .on_pinch(cx.listener(|this, event: &gpui::PinchEvent, _, cx| {
                        this.on_stage_pinch(event, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.on_stage_right_down(event, window, cx);
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                        this.on_stage_mouse_move(event, window, cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                            cx.stop_propagation();
                            this.on_stage_right_up(event, window, cx);
                        }),
                    )
                    .child(canvas)
                    // --- Video Crop, Export & Danmaku ---
                    .children(self.render_danmaku_overlay())
                    .into_any_element()
            }
            Some(_) => {
                let weak_seek = cx.weak_entity();
                let on_seek_lyric: audio_view::LyricSeekCallback =
                    Rc::new(move |seconds, _window, cx| {
                        let _ = weak_seek.update(cx, |this, cx| {
                            let events = this.controller.seek_track_relative(seconds);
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
                // --- Audiophile Engine ---
                let weak_lyrics = cx.weak_entity();
                let on_lyrics_action: crate::lyrics_bar::LyricsBarCallback =
                    Rc::new(move |action, _window, cx| {
                        let _ = weak_lyrics.update(cx, |this, cx| {
                            this.handle_lyrics_bar_action(action, cx);
                        });
                    });
                let palette = theme::palette(cx, &self.controller.config().appearance);
                let appearance = self.controller.config().appearance.clone();
                let locale = self.locale;
                // --- Audio Visuals, Tags & Groups ---
                let weak_edit = cx.weak_entity();
                let on_edit_tags: audio_view::AudioCallback = Rc::new(move |window, cx| {
                    let _ = weak_edit.update(cx, |this, cx| {
                        this.open_edit_tags_for_current(window, cx);
                    });
                });
                let has_local_audio = snapshot
                    .source
                    .as_ref()
                    .and_then(MediaSource::local_path)
                    .is_some();
                let audio_el = audio_view::render_audio_view(AudioViewProps {
                    metadata: self.audio_metadata.as_ref(),
                    artwork: self.audio_artwork.as_ref(),
                    source: snapshot.source.as_ref(),
                    snapshot,
                    lyrics: self.audio_lyrics.as_ref(),
                    show_lyrics: self.show_lyrics,
                    lyrics_scroll: &self.lyrics_scroll_handle,
                    on_seek_lyric: Some(on_seek_lyric),
                    on_toggle_lyrics: Some(on_toggle_lyrics),
                    on_toggle_favorite: Some(on_toggle_favorite),
                    on_lyrics_action: Some(on_lyrics_action),
                    lyrics_fetching: self.lyrics_fetching,
                    palette,
                    locale,
                    // --- Audio Visuals, Tags & Groups ---
                    visualizer_mode: if capabilities::supports_feature(
                        &snapshot.capabilities,
                        BackendFeature::Visualizer,
                    ) {
                        appearance.visualizer_mode
                    } else {
                        lumina_core::VisualizerMode::Off
                    },
                    analysis: Some(&self.audio_analysis_frame),
                    backdrop: self.audio_backdrop,
                    dynamic_backdrop: appearance.dynamic_audio_backdrop,
                    on_edit_tags: has_local_audio.then_some(on_edit_tags),
                });
                div()
                    .id("stage-audio")
                    .size_full()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _window, _cx| {
                            if event.click_count >= 2 {
                                this.cancel_pending_stage_click();
                            }
                        }),
                    )
                    .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                        this.on_stage_click(event, window, cx);
                    }))
                    .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                        this.on_stage_scroll(event, window, cx);
                    }))
                    .on_pinch(cx.listener(|this, event: &gpui::PinchEvent, _, cx| {
                        this.on_stage_pinch(event, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.on_stage_right_down(event, window, cx);
                        }),
                    )
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                        this.on_stage_mouse_move(event, window, cx);
                    }))
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                            cx.stop_propagation();
                            this.on_stage_right_up(event, window, cx);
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
            let label = self.locale.fmt(Key::WelcomeLastSession, &[&title]);
            column = column.child(
                div()
                    .id("welcome-last-session")
                    .mt(px(4.))
                    .px(px(14.))
                    .py(px(8.))
                    .rounded_lg()
                    .bg(hsla(0.0, 0.0, 1.0, 0.06))
                    .border_1()
                    .border_color(hsla(0.0, 0.0, 1.0, 0.10))
                    .text_size(px(12.))
                    .text_color(hsla(0.0, 0.0, 1.0, 0.7))
                    .cursor_pointer()
                    .hover(|style| style.bg(hsla(0.0, 0.0, 1.0, 0.12)))
                    .child(label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.action_toggle_playback(cx);
                    })),
            );
        }
        // --- Profiles & Workflow ---
        if let Some(shelf) = self.render_continue_watching_shelf(cx) {
            column = column.child(shelf);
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
}

impl Drop for PlayerView {
    fn drop(&mut self) {
        self.cancel_embedded_transcript();
        self.controller.shutdown();
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Keep the audio view state fresh even before the pump's first tick.
        self.sync_audio_view(window, cx);
        // --- Video Crop, Export & Danmaku ---
        self.sync_danmaku_overlay(window);

        let snapshot = self.snapshot();
        let controls_visible = self.controls_visible;
        let sidebar_visible = self.sidebar_visible;
        let palette = theme::palette(cx, &self.controller.config().appearance);
        let mini_mode = self.mini_mode;
        let chrome = actions::player_chrome_layout(
            controls_visible,
            mini_mode,
            sidebar_visible,
            window.is_fullscreen(),
        );

        let mini_el = chrome
            .mini_player
            .then(|| mini_player::render_mini_player(self, cx));
        let stage = if chrome.stage {
            self.render_stage(cx)
        } else {
            div().into_any_element()
        };
        let title_bar = chrome
            .title_bar
            .then(|| controls::render_title_bar(self, cx));
        let hud = chrome.hud.then(|| controls::render_hud(self, cx));
        let menu = if mini_mode {
            None
        } else {
            controls::render_menu(self, cx)
        };
        let skip_pill = self.render_skip_pill(palette, cx);
        // --- Profiles & Workflow ---
        let hold_pill = self.render_hold_speed_pill(palette);
        let mono_font = cx.theme().mono_font_family.to_string();
        let ui_font = cx.theme().font_family.to_string();
        let stats = if self.show_stats
            && !mini_mode
            && capabilities::supports_feature(&snapshot.capabilities, BackendFeature::Stats)
        {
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
        let sidebar_el = chrome.sidebar.then(|| sidebar::render_sidebar(self, cx));
        let modal_el = modals::render_modal(self, cx);
        let context_menu_el = if mini_mode {
            None
        } else {
            self.context_menu.as_ref().map(|menu| {
                context_menu::render_context_menu(
                    self,
                    menu,
                    window.viewport_size(),
                    window.is_fullscreen(),
                    cx,
                )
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
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                    this.on_stage_right_up(event, window, cx);
                }),
            )
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.modal.is_some() && matches!(event.keystroke.key.as_str(), "escape" | "esc")
                {
                    this.close_modal(window, cx);
                    cx.stop_propagation();
                }
            }))
            // --- Profiles & Workflow ---
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _window, cx| {
                this.handle_hold_space_key_up(event, cx);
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
                let events = this.adjust_volume_guarded(lumina_core::backend::VOLUME_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| {
                let events = this.adjust_volume_guarded(-lumina_core::backend::VOLUME_STEP);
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
                let events = this.adjust_speed_guarded(-lumina_core::backend::SPEED_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SpeedUp, _, cx| {
                let events = this.adjust_speed_guarded(lumina_core::backend::SPEED_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SpeedReset, _, cx| {
                let events = this.controller.reset_speed();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleSubtitle, _, cx| {
                if !this.supports_feature(BackendFeature::SubtitleTrackSelection) {
                    this.show_feature_unavailable(BackendFeature::SubtitleTrackSelection, cx);
                    return;
                }
                let events = this.controller.cycle_subtitle_track();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleSecondarySubtitle, _, cx| {
                if !this.supports_feature(BackendFeature::SecondarySubtitle) {
                    this.show_feature_unavailable(BackendFeature::SecondarySubtitle, cx);
                    return;
                }
                let events = this.controller.cycle_secondary_subtitle_track();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleAudio, _, cx| {
                if !this.supports_feature(BackendFeature::AudioTrackSelection) {
                    this.show_feature_unavailable(BackendFeature::AudioTrackSelection, cx);
                    return;
                }
                let events = this.controller.cycle_audio_track();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubtitleDelayDown, _, cx| {
                if !this.supports_feature(BackendFeature::SubtitleDelay) {
                    this.show_feature_unavailable(BackendFeature::SubtitleDelay, cx);
                    return;
                }
                let step = this.controller.config().subtitles.delay_step;
                let events = this.controller.adjust_subtitle_delay(-step);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubtitleDelayUp, _, cx| {
                if !this.supports_feature(BackendFeature::SubtitleDelay) {
                    this.show_feature_unavailable(BackendFeature::SubtitleDelay, cx);
                    return;
                }
                let step = this.controller.config().subtitles.delay_step;
                let events = this.controller.adjust_subtitle_delay(step);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleStats, _, cx| {
                this.action_toggle_stats(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, window, cx| {
                this.toggle_sidebar(window, cx);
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
                if !this.supports_feature(BackendFeature::Chapters) {
                    this.show_feature_unavailable(BackendFeature::Chapters, cx);
                    return;
                }
                let events = this.controller.previous_chapter();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ChapterNext, _, cx| {
                if !this.supports_feature(BackendFeature::Chapters) {
                    this.show_feature_unavailable(BackendFeature::Chapters, cx);
                    return;
                }
                let events = this.controller.next_chapter();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &AbLoop, _, cx| {
                if !this.supports_feature(BackendFeature::AbLoop) {
                    this.show_feature_unavailable(BackendFeature::AbLoop, cx);
                    return;
                }
                let events = this.controller.cycle_ab_loop();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &AbLoopClear, _, cx| {
                if !this.supports_feature(BackendFeature::AbLoop) {
                    this.show_feature_unavailable(BackendFeature::AbLoop, cx);
                    return;
                }
                let events = this.controller.clear_ab_loop();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &Screenshot, _, cx| {
                if !this.supports_feature(BackendFeature::Screenshot) {
                    this.show_feature_unavailable(BackendFeature::Screenshot, cx);
                    return;
                }
                let events = this.controller.take_screenshot(ScreenshotMode::Subtitles);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ScreenshotVideo, _, cx| {
                if !this.supports_feature(BackendFeature::Screenshot) {
                    this.show_feature_unavailable(BackendFeature::Screenshot, cx);
                    return;
                }
                let events = this.controller.take_screenshot(ScreenshotMode::Video);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &FrameStepForward, _, cx| {
                if !this.supports_feature(BackendFeature::FrameStep) {
                    this.show_feature_unavailable(BackendFeature::FrameStep, cx);
                    return;
                }
                let events = this.controller.frame_step_forward();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &FrameStepBackward, _, cx| {
                if !this.supports_feature(BackendFeature::FrameStep) {
                    this.show_feature_unavailable(BackendFeature::FrameStep, cx);
                    return;
                }
                let events = this.controller.frame_step_backward();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &AudioDelayDown, _, cx| {
                if !this.supports_feature(BackendFeature::AudioDelay) {
                    this.show_feature_unavailable(BackendFeature::AudioDelay, cx);
                    return;
                }
                let events = this
                    .controller
                    .adjust_audio_delay(-lumina_core::backend::AUDIO_DELAY_STEP_SECS);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &AudioDelayUp, _, cx| {
                if !this.supports_feature(BackendFeature::AudioDelay) {
                    this.show_feature_unavailable(BackendFeature::AudioDelay, cx);
                    return;
                }
                let events = this
                    .controller
                    .adjust_audio_delay(lumina_core::backend::AUDIO_DELAY_STEP_SECS);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &RotateVideo, _, cx| {
                if !this.supports_feature(BackendFeature::VideoTransform) {
                    this.show_feature_unavailable(BackendFeature::VideoTransform, cx);
                    return;
                }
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
                if !this.supports_feature(BackendFeature::VideoTransform) {
                    this.show_feature_unavailable(BackendFeature::VideoTransform, cx);
                    return;
                }
                let events = this.controller.adjust_video_zoom(VIDEO_ZOOM_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                if !this.supports_feature(BackendFeature::VideoTransform) {
                    this.show_feature_unavailable(BackendFeature::VideoTransform, cx);
                    return;
                }
                let events = this.controller.adjust_video_zoom(-VIDEO_ZOOM_STEP);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| {
                if !this.supports_feature(BackendFeature::VideoTransform) {
                    this.show_feature_unavailable(BackendFeature::VideoTransform, cx);
                    return;
                }
                let events = this.controller.reset_video_zoom();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleDeinterlace, _, cx| {
                if !this.supports_feature(BackendFeature::Deinterlace) {
                    this.show_feature_unavailable(BackendFeature::Deinterlace, cx);
                    return;
                }
                let events = this.controller.cycle_deinterlace();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubtitleScaleUp, _, cx| {
                if !this.supports_feature(BackendFeature::SubtitleStyle) {
                    this.show_feature_unavailable(BackendFeature::SubtitleStyle, cx);
                    return;
                }
                let events = this.controller.adjust_subtitle_scale(0.1);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubtitleScaleDown, _, cx| {
                if !this.supports_feature(BackendFeature::SubtitleStyle) {
                    this.show_feature_unavailable(BackendFeature::SubtitleStyle, cx);
                    return;
                }
                let events = this.controller.adjust_subtitle_scale(-0.1);
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSleepTimer, _, cx| {
                this.toggle_menu(MenuKind::SleepTimer, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSubVisibility, _, cx| {
                if !this.supports_feature(BackendFeature::SubtitleVisibility) {
                    this.show_feature_unavailable(BackendFeature::SubtitleVisibility, cx);
                    return;
                }
                let events = this.controller.toggle_subtitle_visibility();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubSeekPrev, _, cx| {
                if !this.supports_feature(BackendFeature::SubtitleCueSeek) {
                    this.show_feature_unavailable(BackendFeature::SubtitleCueSeek, cx);
                    return;
                }
                let events = this.controller.seek_prev_subtitle();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &SubSeekNext, _, cx| {
                if !this.supports_feature(BackendFeature::SubtitleCueSeek) {
                    this.show_feature_unavailable(BackendFeature::SubtitleCueSeek, cx);
                    return;
                }
                let events = this.controller.seek_next_subtitle();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleDeband, _, cx| {
                if !this.supports_feature(BackendFeature::Deband) {
                    this.show_feature_unavailable(BackendFeature::Deband, cx);
                    return;
                }
                let events = this.controller.toggle_deband();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenMediaInfo, window, cx| {
                this.open_media_info_modal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SkipChapter, _, cx| {
                if !this.supports_feature(BackendFeature::Chapters) {
                    this.show_feature_unavailable(BackendFeature::Chapters, cx);
                    return;
                }
                let events = this.controller.skip_active_chapter();
                this.apply_and_show(events, cx);
            }))
            // --- Audiophile Engine ---
            .on_action(cx.listener(|this, _: &LyricsOffsetDown, _, cx| {
                this.action_adjust_lyrics_offset(-0.5, cx);
            }))
            .on_action(cx.listener(|this, _: &LyricsOffsetUp, _, cx| {
                this.action_adjust_lyrics_offset(0.5, cx);
            }))
            // --- Subtitle Study Tools ---
            .on_action(cx.listener(|this, _: &ToggleSentenceRepeat, _, cx| {
                if !this.supports_feature(BackendFeature::ActiveSubtitleCue) {
                    this.show_feature_unavailable(BackendFeature::ActiveSubtitleCue, cx);
                    return;
                }
                let events = this.controller.toggle_sentence_repeat();
                this.apply_and_show(events, cx);
            }))
            // --- Video Crop, Export & Danmaku ---
            .on_action(cx.listener(|this, _: &CycleVideoCrop, _, cx| {
                if !this.supports_feature(BackendFeature::VideoCrop) {
                    this.show_feature_unavailable(BackendFeature::VideoCrop, cx);
                    return;
                }
                let events = this.controller.cycle_video_crop();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleDanmaku, _, cx| {
                this.action_toggle_danmaku(cx);
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                this.shutdown(Some(window));
                window.remove_window();
                cx.quit();
            }))
            // --- Profiles & Workflow ---
            .on_action(cx.listener(|this, _: &CycleProfile, _, cx| {
                let events = this.controller.cycle_profile();
                this.apply_and_show(events, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.open_command_palette_modal(window, cx);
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
                    // --- Profiles & Workflow ---
                    .children(hold_pill)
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
                            // --- Profiles & Workflow ---
                            .children(hold_pill)
                            .children(skip_pill)
                            .children(stats)
                            .children(osd_el)
                            .children(buffering),
                    )
                    .children(sidebar_el)
                    .into_any_element()
            })
            .children(context_menu_el)
            .children(modal_el)
            .children(if chrome.resize_handles {
                resize_handles()
            } else {
                Vec::new()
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

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::{LibraryItem, MediaKind};

    fn probe_item(uri: &str) -> LibraryItem {
        LibraryItem {
            id: 1,
            folder_id: 1,
            uri: uri.to_string(),
            title: "Clip".to_string(),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: None,
            video_width: None,
            video_height: None,
            file_size: Some(1),
            modified_at: Some(7),
            scanned_at: 1,
        }
    }

    #[test]
    fn probe_worker_restart_fresh_queue_reoffers_in_flight_items() {
        let item = probe_item("/tmp/clip.mp4");
        let mut old_queue = probe_queue::VideoProbeQueue::new();
        assert_eq!(
            old_queue
                .enqueue_page(std::slice::from_ref(&item), 10)
                .len(),
            1
        );
        // Restarting replaces the queue so previously in-flight work is
        // offered again to the worker started with the new ffmpeg binary.
        let mut restarted_queue = probe_queue::VideoProbeQueue::new();
        let requests = restarted_queue.enqueue_page(&[item], 10);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].path, PathBuf::from("/tmp/clip.mp4"));
    }
}
