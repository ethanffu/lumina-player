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
pub use subtitles::{
    ExternalSubtitleCandidate, SubtitleAlignment, SubtitleCue, SubtitleDiscoveryResult,
    SubtitleFormat, SubtitleStyle, SubtitleStylePreset, discover_for_media,
    is_supported_subtitle_path, language_from_filename, resolve_sandbox_path,
};
