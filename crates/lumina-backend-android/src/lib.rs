//! # lumina-backend-android
//!
//! Pure-Rust contract layer for the Android Media3/ExoPlayer playback backend.
//!
//! * [`ExoPlayerBackend`] implements [`lumina_core::PlaybackBackend`] without
//!   any JNI, libmpv, GPUI or Android SDK link dependencies, so the command
//!   matrix, generation sequencing and host event translation are
//!   host-testable.
//! * [`exoplayer`] defines the JSON wire DTOs (`ExoPlayerOp`,
//!   `ExoPlayerEvent`, `ExoPlayerCapabilities`) exchanged with the Kotlin
//!   app shell.
//! * [`bridge`] contains the serializable action/event/snapshot projections
//!   used by the `lumina-android-bridge` JNI crate.
//!
//! The Kotlin host (`Media3Host.kt` / `LuminaBridge.kt`) owns the native
//! `ExoPlayer` instance and surface binding; this crate only negotiates
//! commands, capabilities and playback state transitions.

mod backend;
pub mod bridge;
pub mod exoplayer;
pub mod parity;

pub use backend::ExoPlayerBackend;
pub use bridge::{
    BridgeAction, BridgeCapabilitiesResponse, BridgeEvent, BridgeEventsResponse, BridgePlaylist,
    BridgePlaylistItem, BridgeSnapshot, MAX_VIEWPORT_DIMENSION, UiCapabilitiesJson, execute_action,
    parse_bridge_action, parse_exoplayer_event,
};
pub use exoplayer::{
    ANDROID_API_VERSION, CommandKind, EXOPLAYER_VOLUME_MAX_PERCENT, ExoPlayerCapabilities,
    ExoPlayerEvent, ExoPlayerEventKind, ExoPlayerOp, ExoPlayerOpKind, ExoPlayerState, SpeedRange,
    SubtitleStyleOp, ViewportSize,
};
pub use parity::{
    ANDROID_PARITY_FEATURES, AndroidParitySnapshot, DegradeDecisionJson, ExemptionJson,
    ExemptionsJson, P2PlatformCapabilitiesJson, PARITY_FEATURE_KEYS, ParityCapabilitiesJson,
};
