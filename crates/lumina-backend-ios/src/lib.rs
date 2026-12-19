//! # lumina-backend-ios
//!
//! Pure-Rust contract layer for the iOS/iPadOS AVFoundation playback backend.
//!
//! * [`IosBackend`] implements [`lumina_core::PlaybackBackend`] without any
//!   Swift, AVFoundation, libmpv, GPUI or Apple link dependency, so the command
//!   matrix, generation sequencing and host event translation are
//!   host-testable on Linux.
//! * [`avplayer`] defines the JSON wire DTOs (`IosOp`, `IosEvent`,
//!   `IosCapabilities`) exchanged with the Swift shell.
//! * [`bridge`] contains the serializable action/event/snapshot projections
//!   used by the `lumina-ios-bridge` C ABI static library.
//!
//! The Swift host owns the native `AVPlayer` instance and `AVPlayerLayer`
//! surface binding; this crate only negotiates commands, capabilities and
//! playback state transitions.

pub mod avplayer;
mod backend;
pub mod bridge;
pub mod p2;
pub mod parity;
pub mod subtitle;

pub use avplayer::{
    CommandKind, IOS_API_VERSION, IOS_VOLUME_MAX_PERCENT, IosCapabilities, IosEvent, IosEventKind,
    IosOp, IosOpKind, IosState, SpeedRange, ViewportSize,
};
pub use backend::IosBackend;
pub use bridge::{
    AppearanceSnapshotDto, BridgeAction, BridgeActionOutcome, BridgeEvent, BridgeEventsResponse,
    BridgePlaylist, BridgePlaylistItem, BridgeSnapshot, execute_action, execute_host_action,
    parse_bridge_action, parse_ios_event,
};
pub use p2::{
    CustomSmartPlaylistViewDto, FavoriteEntryDto, GlobalSearchGroupDto, GlobalSearchHitDto,
    GlobalSearchResultDto, HistoryEntryDto, LibraryFolderDto, LibraryItemDto, LibraryPageDto,
    LibraryQueryDto, LibraryWatchedFilter, MetadataUpdateOutcomeDto, SavedPlaylistDto,
    SavedPlaylistItemDto, SmartPlaylistKindDto, VideoMetadataProbeCursorDto, media_kind_for_uri,
    project_library_items, project_library_items_page, project_library_page,
    project_missing_metadata_page, scan_and_sync_folder, source_from_storage_uri,
};
pub use parity::{
    IOS_CONTENT_BRIDGE_ACTIONS, IOS_CONTENT_PARITY_FEATURES, IOS_IMPLEMENTED_PARITY_FEATURES,
    IosCapabilityWire, IosExemptionStatus, IosExemptions, IosP2PlatformCapabilities,
    IosParityCapabilities, IosUiCapabilities, all_parity_feature_ids,
};
pub use subtitle::{
    ActiveSubtitleCueDto, ExternalSubtitleCandidateDto, SubtitleAlignmentDto,
    SubtitleDiscoveryResultDto, SubtitleLoadSummary, SubtitleOverlayError, SubtitleOverlaySnapshot,
    SubtitleOverlayState, SubtitleProjection, SubtitleStyleDto, path_from_uri,
};
