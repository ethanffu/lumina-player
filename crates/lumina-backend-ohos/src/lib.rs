//! # lumina-backend-ohos
//!
//! Pure-Rust contract layer for the HarmonyOS `AVPlayer` playback backend.
//!
//! * [`AvPlayerBackend`] implements [`lumina_core::PlaybackBackend`] without
//!   any NAPI, libmpv, GPUI or OHOS link dependencies, so the command matrix,
//!   generation sequencing and host event translation are host-testable.
//! * [`avplayer`] defines the JSON wire DTOs (`AvPlayerOp`, `AvPlayerEvent`,
//!   `AvPlayerCapabilities`) exchanged with the ArkTS shell.
//! * [`bridge`] contains the serializable action/event/snapshot projections
//!   used by the `lumina-ohos-bridge` NAPI crate.
//!
//! The ArkTS host (`AvPlayerHost.ets`) owns the native `AVPlayer` instance and
//! surface binding; this crate only negotiates commands, capabilities and
//! playback state transitions.

pub mod avplayer;
mod backend;
pub mod bridge;

pub use avplayer::{
    AVPLAYER_VOLUME_MAX_PERCENT, AvPlayerCapabilities, AvPlayerEvent, AvPlayerEventKind,
    AvPlayerOp, AvPlayerOpKind, AvPlayerState, CommandKind, OHOS_API_VERSION, SpeedRange,
    UiCapabilityProjection, ViewportSize, source_requires_network, url_requires_network,
    validate_media_source, validate_uri_source, validate_url,
};
pub use backend::AvPlayerBackend;
pub use bridge::{
    BridgeAction, BridgeCapabilitiesResponse, BridgeCapabilityMetadata, BridgeEvent,
    BridgeEventsResponse, BridgePlaylist, BridgePlaylistItem, BridgeSnapshot,
    MAX_VIEWPORT_DIMENSION, execute_action, execute_action_with_backend, parse_av_player_event,
    parse_bridge_action, validate_bridge_action,
};
