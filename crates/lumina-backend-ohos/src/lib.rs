//! # lumina-backend-ohos
//!
//! Pure-Rust contract layer for the HarmonyOS `AVPlayer` playback backend.
//!
//! * [`AvPlayerBackend`] implements [`lumina_core::PlaybackBackend`] without
//!   any NAPI, libmpv, GPUI or OHOS link dependencies, so the command matrix,
//!   generation sequencing and host event translation are host-testable.
//! * [`avplayer`] defines the JSON wire DTOs (`AvPlayerOp`, `AvPlayerEvent`,
//!   `AvPlayerCapabilities`) exchanged with the ArkTS shell.
//! * [`bridge`] contains the serializable action/event/snapshot/capability
//!   projections used by the `lumina-ohos-bridge` NAPI crate.
//! * [`subtitles`] pins the mobile P2 subtitle discovery/styling DTOs and
//!   maps them onto the shared `lumina-core` subtitle config/parser.
//!
//! The ArkTS host (`AvPlayerHost.ets`) owns the native `AVPlayer` instance and
//! surface binding; this crate only negotiates commands, capabilities and
//! playback state transitions. External subtitles are rendered by the ArkTS
//! overlay from the parsed shared subtitle document and snapshot style fields.

pub mod avplayer;
mod backend;
pub mod bridge;
pub mod content;
pub mod subtitles;

pub use avplayer::{
    AVPLAYER_VOLUME_MAX_PERCENT, AvPlayerCapabilities, AvPlayerEvent, AvPlayerEventKind,
    AvPlayerOp, AvPlayerOpKind, AvPlayerState, CommandKind, OHOS_API_VERSION, SpeedRange,
    UiCapabilityProjection, ViewportSize, source_requires_network, url_requires_network,
    validate_media_source, validate_uri_source, validate_url,
};
pub use backend::{AvPlayerBackend, EXTERNAL_SUBTITLE_TRACK_ID_BASE};
pub use bridge::{
    BridgeAction, BridgeCapabilitiesResponse, BridgeCapabilityMetadata, BridgeEvent,
    BridgeEventAssembler, BridgeEventsResponse, BridgeExemptions, BridgePlaylist,
    BridgePlaylistItem, BridgeShortcutDefinition, BridgeSnapshot, ExemptionStatus,
    MAX_VIEWPORT_DIMENSION, P2PlatformCapabilitiesProjection, ParityCapabilitiesProjection,
    PlatformCapabilitiesProjection, SubtitleCueTracker, execute_action,
    execute_action_with_backend, ohos_shortcut, ohos_shortcuts, parse_av_player_event,
    parse_bridge_action, validate_bridge_action,
};
pub use content::{
    BridgeContentSnapshot, CONTINUE_WATCHING_LIMIT, ContentSessionState, ContentSnapshotCache,
    CustomSmartPlaylistView, DEFAULT_HISTORY_LIMIT, DEFAULT_LIBRARY_ITEM_LIMIT, FavoriteView,
    GlobalSearchHitView, HistoryEntryView, LibraryFilter, LibraryFolderView, LibraryItemResumeView,
    LibraryItemView, LibraryProbeView, LibraryScanView, LibraryThumbnailView,
    MAX_CUSTOM_SMART_PLAYLISTS_PROJECTION, MAX_FAVORITES_PROJECTION, MAX_HISTORY_LIMIT,
    MAX_LIBRARY_ITEM_LIMIT, MAX_SAVED_PLAYLIST_ITEMS_PROJECTION, MAX_SAVED_PLAYLISTS_PROJECTION,
    MAX_TAGS_PROJECTION, MediaTagView, SavedPlaylistItemView, SavedPlaylistView, SmartPlaylistView,
    execute_apply_library_scan, execute_export_m3u, execute_import_m3u,
    execute_scan_library_folder, execute_toggle_favorite, execute_update_media_tag, favorite_items,
    library_filter_items, open_or_enqueue_items, project_bridge_content, validate_content_action,
    validate_media_reference,
};
pub use subtitles::{
    ExternalSubtitleCandidate, SubtitleAlignment, SubtitleCue, SubtitleDiscoveryResult,
    SubtitleFormat, SubtitleStyle, SubtitleStylePreset, discover_for_media,
    is_supported_subtitle_path, language_from_filename, resolve_sandbox_path,
};
