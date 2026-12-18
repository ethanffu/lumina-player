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

pub use avplayer::{
    CommandKind, IOS_API_VERSION, IOS_VOLUME_MAX_PERCENT, IosCapabilities, IosEvent, IosEventKind,
    IosOp, IosOpKind, IosState, SpeedRange, ViewportSize,
};
pub use backend::IosBackend;
pub use bridge::{
    BridgeAction, BridgeEvent, BridgeEventsResponse, BridgePlaylist, BridgePlaylistItem,
    BridgeSnapshot, execute_action, parse_bridge_action, parse_ios_event,
};
